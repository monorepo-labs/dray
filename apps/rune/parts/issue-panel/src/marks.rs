//! A tracker's own marks: status rings, priority bars, label colours, logos,
//! and the two glyph menus that change them.
//!
//! `IssueStateIcon.tsx`, `IssueLabelChip.tsx`, `IssueMenus.tsx`, `TrackerIcon.tsx`
//! and `issueColor.ts`, held here until `ui-issues` draws them for every screen.

use ui_base::dray_core::issues::{IssueLabel, IssuePriority, IssueState, IssueStateKind, IssueTracker};
use ui_base::icons::dray;
use ui_base::kit::{At, Item, Menu, menu_trigger};
use ui_base::rune::{Color, Cursor, El, Icon, Side, Tx, el, icon, row, text};
use ui_base::theme::Theme;
use ui_base::{App, fade, radius, type_};

use crate::data::{self, Issues, Name, Patch, Trackers};

macro_rules! ring {
    ($name:literal, $wedge:literal) => {
        Icon::svg(
            $name,
            concat!(
                r##"<svg width="14" height="14" viewBox="0 0 14 14" fill="none"><rect x="1" y="1" width="12" height="12" rx="6" stroke="currentColor" stroke-width="1.5"/>"##,
                $wedge,
                "</svg>"
            ),
        )
    };
}

/// Linear draws progress as a wedge in an outlined circle: a quarter, then a half.
static EMPTY: Icon = ring!("issue-ring", "");
static QUARTER: Icon = ring!(
    "issue-ring-quarter",
    r##"<path transform="translate(3.5,3.5)" fill="currentColor" d="M 3.5,3.5 L 3.5,0 A 3.5,3.5 0 0,1 7,3.5 z"/>"##
);
static HALF: Icon = ring!(
    "issue-ring-half",
    r##"<path transform="translate(3.5,3.5)" fill="currentColor" d="M 3.5,3.5 L 3.5,0 A 3.5,3.5 0 0,1 3.5,7 z"/>"##
);
static COMPLETED: Icon = Icon::svg(
    "issue-completed",
    r##"<svg width="14" height="14" viewBox="0 0 14 14" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M7 0C3.13401 0 0 3.13401 0 7C0 10.866 3.13401 14 7 14C10.866 14 14 10.866 14 7C14 3.13401 10.866 0 7 0ZM11.101 5.10104C11.433 4.76909 11.433 4.23091 11.101 3.89896C10.7691 3.56701 10.2309 3.56701 9.89896 3.89896L5.5 8.29792L4.10104 6.89896C3.7691 6.56701 3.2309 6.56701 2.89896 6.89896C2.56701 7.2309 2.56701 7.7691 2.89896 8.10104L4.89896 10.101C5.2309 10.433 5.7691 10.433 6.10104 10.101L11.101 5.10104Z"/></svg>"##,
);
static CANCELED: Icon = Icon::svg(
    "issue-canceled",
    r##"<svg width="14" height="14" viewBox="0 0 14 14" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M7 14C10.866 14 14 10.866 14 7C14 3.13401 10.866 0 7 0C3.13401 0 0 3.13401 0 7C0 10.866 3.13401 14 7 14ZM5.03033 3.96967C4.73744 3.67678 4.26256 3.67678 3.96967 3.96967C3.67678 4.26256 3.67678 4.73744 3.96967 5.03033L5.93934 7L3.96967 8.96967C3.67678 9.26256 3.67678 9.73744 3.96967 10.0303C4.26256 10.3232 4.73744 10.3232 5.03033 10.0303L7 8.06066L8.96967 10.0303C9.26256 10.3232 9.73744 10.3232 10.0303 10.0303C10.3232 9.73744 10.3232 9.26256 10.0303 8.96967L8.06066 7L10.0303 5.03033C10.3232 4.73744 10.3232 4.26256 10.0303 3.96967C9.73744 3.67678 9.26256 3.67678 8.96967 3.96967L7 5.93934L5.03033 3.96967Z"/></svg>"##,
);
static BACKLOG: Icon = Icon::svg("issue-backlog", include_str!("backlog.svg"));

static URGENT: Icon = Icon::svg(
    "priority-urgent",
    r##"<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><path d="M3 1C1.91067 1 1 1.91067 1 3V13C1 14.0893 1.91067 15 3 15H13C14.0893 15 15 14.0893 15 13V3C15 1.91067 14.0893 1 13 1H3ZM7 4L9 4L8.75391 8.99836H7.25L7 4ZM9 11C9 11.5523 8.55228 12 8 12C7.44772 12 7 11.5523 7 11C7 10.4477 7.44772 10 8 10C8.55228 10 9 10.4477 9 11Z"/></svg>"##,
);
static UNSET: Icon = Icon::svg(
    "priority-none",
    r##"<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><rect x="1.5" y="7.25" width="3" height="1.5" rx="0.5"/><rect x="6.5" y="7.25" width="3" height="1.5" rx="0.5"/><rect x="11.5" y="7.25" width="3" height="1.5" rx="0.5"/></svg>"##,
);

macro_rules! bars {
    ($name:literal, $second:literal, $third:literal) => {
        Icon::svg(
            $name,
            concat!(
                r##"<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><rect x="1.5" y="8" width="3" height="6" rx="1"/><rect x="6.5" y="5" width="3" height="9" rx="1" fill-opacity=""##,
                $second,
                r##""/><rect x="11.5" y="2" width="3" height="12" rx="1" fill-opacity=""##,
                $third,
                r##""/></svg>"##
            ),
        )
    };
}

static LOW: Icon = bars!("priority-low", "0.25", "0.25");
static MEDIUM: Icon = bars!("priority-medium", "1", "0.25");
static HIGH: Icon = bars!("priority-high", "1", "1");

/// Linear's own colours, for a state that brings none.
fn kind_color(kind: IssueStateKind) -> &'static str {
    match kind {
        IssueStateKind::Triage => "#e2a336",
        IssueStateKind::Backlog | IssueStateKind::Other => "#bec2c8",
        IssueStateKind::Unstarted => "#e2e2e2",
        IssueStateKind::Started => "#f2c94c",
        IssueStateKind::Completed => "#5e6ad2",
        IssueStateKind::Canceled => "#95a2b3",
    }
}

/// The most luminous a mark may be on a light page: 3:1 against white.
const MAX_LIGHT_LUMINANCE: f64 = 0.3;

fn hex(color: &str) -> Option<[f64; 3]> {
    let digits = color.trim().strip_prefix('#').filter(|d| d.len() == 6)?;
    let n = u32::from_str_radix(digits, 16).ok()?;
    Some([(n >> 16) & 255, (n >> 8) & 255, n & 255].map(f64::from))
}

fn luminance([r, g, b]: [f64; 3]) -> f64 {
    let linear = |channel: f64| {
        let c = channel / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// The tracker's colour, darkened on a light page until it reads, its hue kept.
/// `None` for one that isn't `#rrggbb`.
fn readable(color: &str, light: bool) -> Option<Color> {
    let rgb = hex(color)?;
    let mut out = rgb;
    let mut scale = 1.0;
    // Measured again on the rounded channels: one pass leaves `#f2c94c` short.
    for _ in 0..8 {
        let l = luminance(out);
        if !light || l <= MAX_LIGHT_LUMINANCE {
            break;
        }
        scale *= (MAX_LIGHT_LUMINANCE / l).powf(1.0 / 2.4);
        out = rgb.map(|channel| (channel * scale).round());
    }
    let [r, g, b] = out.map(|channel| channel as u32);
    Some(Color::srgb(r << 16 | g << 8 | b))
}

/// A status, by shape for what kind it is and by the tracker's own colour.
/// `label` is what a screen reader says, where nothing beside it does.
pub fn state(look: &Theme, kind: IssueStateKind, color: &str, label: Option<&str>) -> El {
    let shape = match kind {
        IssueStateKind::Completed => &COMPLETED,
        IssueStateKind::Canceled => &CANCELED,
        IssueStateKind::Backlog => &BACKLOG,
        IssueStateKind::Triage => &QUARTER,
        IssueStateKind::Started => &HALF,
        IssueStateKind::Unstarted | IssueStateKind::Other => &EMPTY,
    };
    let ink = readable(color, !look.dark).or_else(|| readable(kind_color(kind), !look.dark));
    let mark = icon(shape, 14.0).color(ink.unwrap_or(look.c.muted_foreground));
    match label {
        Some(label) => mark.role("image").label(label),
        None => mark,
    }
}

/// The levels in the order their menu lists them.
pub const PRIORITIES: [IssuePriority; 5] = [
    IssuePriority::Urgent,
    IssuePriority::High,
    IssuePriority::Medium,
    IssuePriority::Low,
    IssuePriority::None,
];

pub fn priority_label(priority: IssuePriority) -> &'static str {
    match priority {
        IssuePriority::None => "No priority",
        IssuePriority::Low => "Low priority",
        IssuePriority::Medium => "Medium priority",
        IssuePriority::High => "High priority",
        IssuePriority::Urgent => "Urgent",
    }
}

/// A priority's mark. Three flat dashes for none, so a column of them never moves.
pub fn priority(look: &Theme, priority: IssuePriority) -> El {
    let c = &look.c;
    let (shape, ink) = match priority {
        IssuePriority::Urgent => (&URGENT, c.destructive),
        IssuePriority::High => (&HIGH, c.muted_foreground),
        IssuePriority::Medium => (&MEDIUM, c.muted_foreground),
        IssuePriority::Low => (&LOW, c.muted_foreground),
        IssuePriority::None => (&UNSET, fade(c.muted_foreground, 0.5)),
    };
    icon(shape, 16.0)
        .color(ink)
        .role("image")
        .label(priority_label(priority))
}

/// The same mark on a menu's row, which it brightens with. Urgent keeps its red.
pub fn row_priority(look: &Theme, level: IssuePriority) -> El {
    let mark = priority(look, level);
    match level {
        IssuePriority::Urgent => mark,
        _ => mark.group_color(look.var("--accent-foreground")),
    }
}

/// A label's colour alone, beside a name already written.
pub fn dot(look: &Theme, label: &IssueLabel) -> El {
    let ink = readable(&label.color, !look.dark).unwrap_or(look.c.muted_foreground);
    el().size(8.0, 8.0).radius(4.0).fill(ink)
}

/// A label, in the colour the tracker gave it.
pub fn chip(look: &Theme, label: &IssueLabel) -> El {
    let ink = readable(&label.color, !look.dark);
    row()
        .key(format!("label/{}", label.name))
        .px(7.0)
        .py(2.0)
        .radius(100.0)
        .border(1.0, ink.unwrap_or(look.c.border))
        .child(
            text(label.name.clone())
                .font(type_::UI)
                .color(ink.unwrap_or(look.c.foreground))
                .wrap(),
        )
}

/// A tracker's logo at `size`. A plugin's own picture waits on `ui-issues`, so
/// one draws its first letter, as React does for a plugin that ships none.
pub fn tracker(look: &Theme, trackers: &Trackers, tracker: IssueTracker, size: f32) -> El {
    let logo = match tracker {
        IssueTracker::Linear => &dray::LINEAR,
        IssueTracker::Github => &dray::GIT_HUB,
        IssueTracker::Gitlab => &dray::GIT_LAB,
        IssueTracker::Plugin(_) => {
            let initial: String = trackers.name(tracker).chars().take(1).collect();
            let letter = text(initial.to_uppercase()).font(type_::medium(type_::XS));
            return row().size(size, size).center().child(letter.color(look.c.foreground));
        }
    };
    icon(logo, size).color(look.c.foreground)
}

/// A mark that opens a menu, drawn as the mark alone until the pointer is on it.
fn trigger(look: &Theme, id: String, label: String, open: bool, mark: El) -> El {
    let menu = id.clone();
    let e = row()
        .key(id)
        .role("button")
        .label(label)
        .expanded(open)
        .mt(-4.0)
        .mb(-4.0)
        .ml(-4.0)
        .mr(-4.0)
        .padding(4.0)
        .items_center()
        .radius(radius::MD)
        .cursor(Cursor::Default)
        .hover_fill(look.var("--sidebar-accent"))
        .focus_ring(2.0, 0.0, look.var("--sidebar-ring"))
        .child(mark);
    menu_trigger(e, move |app: &mut App, _: &mut Tx| {
        app.open_menu(menu.clone(), At::Key(menu.clone(), Side::Bottom))
    })
}

fn glyph_menu(app: &App, id: String, label: String, mark: El, rows: Vec<Item<App>>) -> El {
    let open = app.menu(&id).is_some();
    if let Some(menu) = app.menu(&id) {
        let numbered = rows.into_iter().zip(1u8..).map(|(row, n)| match n {
            ..=9 => row.digit(n).into(),
            _ => row.into(),
        });
        // Cut to the room there is, a team's long list of states scrolls.
        let menu = Menu::new(format!("{id}/menu"), menu.at.clone(), numbered.collect())
            .width(208.0)
            .max_height(app.window.get().size.1);
        app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
    }
    trigger(app.look(), id, label, open, mark)
}

/// The issue's status, and the ones its team moves it between.
pub fn status_menu(app: &App, issue: &Name, now: &IssueState, states: &[IssueState]) -> El {
    let look = app.look();
    // No menu beats one that opens empty.
    if states.is_empty() {
        return state(look, now.kind, &now.color, Some(&now.name));
    }
    let rows = states.iter().map(|to| {
        let (issue, patch) = (issue.clone(), to.clone());
        Item::new(to.name.clone())
            .lead(state(look, to.kind, &to.color, None))
            .checkbox(to.id == now.id)
            .on_select(move |app: &mut App, _: &mut Tx| {
                let patch = Patch {
                    state: Some(patch.clone()),
                    priority: None,
                };
                data::update(app, &issue, patch);
            })
    });
    glyph_menu(
        app,
        format!("issue-status/{}", issue.identifier),
        format!("Status: {}", now.name),
        state(look, now.kind, &now.color, None),
        rows.collect(),
    )
}

/// The issue's priority, and the four others.
pub fn priority_menu(app: &App, issue: &Name, now: IssuePriority) -> El {
    let look = app.look();
    let rows = PRIORITIES.into_iter().map(|to| {
        let issue = issue.clone();
        Item::new(priority_label(to))
            .lead(row_priority(look, to))
            .checkbox(to == now)
            .on_select(move |app: &mut App, _: &mut Tx| {
                let patch = Patch {
                    state: None,
                    priority: Some(to),
                };
                data::update(app, &issue, patch);
            })
    });
    glyph_menu(
        app,
        format!("issue-priority/{}", issue.identifier),
        priority_label(now).into(),
        priority(look, now),
        rows.collect(),
    )
}

/// The trackers as last read, or none.
pub fn trackers(app: &App) -> &Trackers {
    static NONE: std::sync::LazyLock<Trackers> = std::sync::LazyLock::new(Trackers::default);
    app.part::<Issues>().map_or(&NONE, |i| &i.trackers)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `issueColor.test.ts`'s own cases.
    #[test]
    fn a_pale_colour_darkens_on_a_light_page_and_keeps_its_hue() {
        for pale in ["#f2c94c", "#e2e2e2", "#ffffff"] {
            let c = readable(pale, true).unwrap();
            let channels = [c.r, c.g, c.b].map(|v| f64::from(ui_base::rune::color::srgb_encode(v)) * 255.0);
            assert!(luminance(channels) <= MAX_LIGHT_LUMINANCE + 1e-3, "{pale}");
        }
        assert_eq!(readable("#f2c94c", false), Some(Color::srgb(0xf2c94c)));
        assert_eq!(readable("#5e6ad2", true), Some(Color::srgb(0x5e6ad2)));
        assert_eq!(readable("green", true), None);
    }
}
