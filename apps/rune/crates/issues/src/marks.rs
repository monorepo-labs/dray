//! Linear's own status and priority marks (`components/IssueStateIcon.tsx`),
//! redrawn rather than approximated: a reader from the tracker knows them by shape.
//!
//! Here and not in `ui-icons`: the colours go through [`crate::readable`]. And
//! a tracker's mark with what the server says of its plugin.

use dray_core::issues::{IssuePriority, IssueStateKind, IssueTracker};
use rune::{Color, El, Icon, icon};
use ui_base::App;
use ui_base::icons::{self, Ink};
use ui_base::theme::{Theme, fade};

use crate::color::ink;

/// A tracker's mark (`TrackerIcon.tsx`): a plugin's own picture, or its first
/// letter where it ships none or is gone. `listed` is the marketplace's copy,
/// for one not installed yet.
pub fn tracker_icon(app: &App, tracker: IssueTracker, listed: Option<&str>, size: f32, ink: impl Into<Ink>) -> El {
    let plugins = crate::data(app).plugins();
    let picture = plugins.get(tracker).and_then(|p| p.icon.as_deref()).or(listed);
    icons::tracker_icon(tracker, Some(plugins.name(tracker)), picture, size, ink)
}

/// Linear's defaults, for where only the kind is known: a group's heading
/// names several states, each perhaps with a colour of its own.
const fn kind_color(kind: IssueStateKind) -> &'static str {
    match kind {
        IssueStateKind::Triage => "#e2a336",
        IssueStateKind::Backlog | IssueStateKind::Other => "#bec2c8",
        IssueStateKind::Unstarted => "#e2e2e2",
        IssueStateKind::Started => "#f2c94c",
        IssueStateKind::Completed => "#5e6ad2",
        IssueStateKind::Canceled => "#95a2b3",
    }
}

/// A status, 14px: its shape from the kind, its colour the tracker's where it
/// gave one. `label` is the state's own name, for a screen reader.
pub fn state_icon(look: &Theme, kind: IssueStateKind, color: Option<&str>, label: Option<&str>) -> El {
    let mark = match kind {
        IssueStateKind::Completed => &DONE,
        IssueStateKind::Canceled => &CANCELED,
        IssueStateKind::Backlog => &BACKLOG,
        // The pie inside the ring is how far along the work is.
        IssueStateKind::Triage => &QUARTER,
        IssueStateKind::Started => &HALF,
        IssueStateKind::Unstarted | IssueStateKind::Other => &RING,
    };
    let color = color.filter(|c| !c.is_empty()).unwrap_or(kind_color(kind));
    let mark = icon(mark, 14.0).color(ink(color, !look.dark).unwrap_or(look.c.foreground));
    match label {
        Some(label) => mark.role("img").label(label),
        None => mark.a11y_hidden(),
    }
}

/// Each priority and its words, from the first to the last.
pub const PRIORITY_LABEL: [(IssuePriority, &str); 5] = [
    (IssuePriority::Urgent, "Urgent"),
    (IssuePriority::High, "High priority"),
    (IssuePriority::Medium, "Medium priority"),
    (IssuePriority::Low, "Low priority"),
    (IssuePriority::None, "No priority"),
];

pub fn priority_label(priority: IssuePriority) -> &'static str {
    PRIORITY_LABEL[priority as usize].1
}

/// A priority, 16px. Drawn for none too, as three flat dashes: a mark on some
/// rows only would shift every title beside it.
pub fn priority_icon(look: &Theme, priority: IssuePriority) -> El {
    let mark = match priority {
        IssuePriority::Urgent => &URGENT,
        IssuePriority::High => &HIGH,
        IssuePriority::Medium => &MEDIUM,
        IssuePriority::Low => &LOW,
        IssuePriority::None => &NO_PRIORITY,
    };
    icon(mark, 16.0)
        .color(priority_ink(look, priority))
        .role("img")
        .label(priority_label(priority))
}

fn priority_ink(look: &Theme, priority: IssuePriority) -> Color {
    match priority {
        IssuePriority::Urgent => look.c.destructive,
        IssuePriority::None => fade(look.c.muted_foreground, 0.5),
        _ => look.c.muted_foreground,
    }
}

static DONE: Icon = Icon::svg(
    "state-done",
    r##"<svg width="14" height="14" viewBox="0 0 14 14" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M7 0C3.13401 0 0 3.13401 0 7C0 10.866 3.13401 14 7 14C10.866 14 14 10.866 14 7C14 3.13401 10.866 0 7 0ZM11.101 5.10104C11.433 4.76909 11.433 4.23091 11.101 3.89896C10.7691 3.56701 10.2309 3.56701 9.89896 3.89896L5.5 8.29792L4.10104 6.89896C3.7691 6.56701 3.2309 6.56701 2.89896 6.89896C2.56701 7.2309 2.56701 7.7691 2.89896 8.10104L4.89896 10.101C5.2309 10.433 5.7691 10.433 6.10104 10.101L11.101 5.10104Z"/></svg>"##,
);
static CANCELED: Icon = Icon::svg(
    "state-canceled",
    r##"<svg width="14" height="14" viewBox="0 0 14 14" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M7 14C10.866 14 14 10.866 14 7C14 3.13401 10.866 0 7 0C3.13401 0 0 3.13401 0 7C0 10.866 3.13401 14 7 14ZM5.03033 3.96967C4.73744 3.67678 4.26256 3.67678 3.96967 3.96967C3.67678 4.26256 3.67678 4.73744 3.96967 5.03033L5.93934 7L3.96967 8.96967C3.67678 9.26256 3.67678 9.73744 3.96967 10.0303C4.26256 10.3232 4.73744 10.3232 5.03033 10.0303L7 8.06066L8.96967 10.0303C9.26256 10.3232 9.73744 10.3232 10.0303 10.0303C10.3232 9.73744 10.3232 9.26256 10.0303 8.96967L8.06066 7L10.0303 5.03033C10.3232 4.73744 10.3232 4.26256 10.0303 3.96967C9.73744 3.67678 9.26256 3.67678 8.96967 3.96967L7 5.93934L5.03033 3.96967Z"/></svg>"##,
);
static BACKLOG: Icon = Icon::svg(
    "state-backlog",
    r##"<svg width="14" height="14" viewBox="0 0 14 14" fill="currentColor"><path d="M13.9408 7.91426L11.9576 7.65557C11.9855 7.4419 12 7.22314 12 7C12 6.77686 11.9855 6.5581 11.9576 6.34443L13.9408 6.08573C13.9799 6.38496 14 6.69013 14 7C14 7.30987 13.9799 7.61504 13.9408 7.91426ZM13.4688 4.32049C13.2328 3.7514 12.9239 3.22019 12.5538 2.73851L10.968 3.95716C11.2328 4.30185 11.4533 4.68119 11.6214 5.08659L13.4688 4.32049ZM11.2615 1.4462L10.0428 3.03204C9.69815 2.76716 9.31881 2.54673 8.91341 2.37862L9.67951 0.531163C10.2486 0.767153 10.7798 1.07605 11.2615 1.4462ZM7.91426 0.0591659L7.65557 2.04237C7.4419 2.01449 7.22314 2 7 2C6.77686 2 6.5581 2.01449 6.34443 2.04237L6.08574 0.059166C6.38496 0.0201343 6.69013 0 7 0C7.30987 0 7.61504 0.0201343 7.91426 0.0591659ZM4.32049 0.531164L5.08659 2.37862C4.68119 2.54673 4.30185 2.76716 3.95716 3.03204L2.73851 1.4462C3.22019 1.07605 3.7514 0.767153 4.32049 0.531164ZM1.4462 2.73851L3.03204 3.95716C2.76716 4.30185 2.54673 4.68119 2.37862 5.08659L0.531164 4.32049C0.767153 3.7514 1.07605 3.22019 1.4462 2.73851ZM0.0591659 6.08574C0.0201343 6.38496 0 6.69013 0 7C0 7.30987 0.0201343 7.61504 0.059166 7.91426L2.04237 7.65557C2.01449 7.4419 2 7.22314 2 7C2 6.77686 2.01449 6.5581 2.04237 6.34443L0.0591659 6.08574ZM0.531164 9.67951L2.37862 8.91341C2.54673 9.31881 2.76716 9.69815 3.03204 10.0428L1.4462 11.2615C1.07605 10.7798 0.767153 10.2486 0.531164 9.67951ZM2.73851 12.5538L3.95716 10.968C4.30185 11.2328 4.68119 11.4533 5.08659 11.6214L4.32049 13.4688C3.7514 13.2328 3.22019 12.9239 2.73851 12.5538ZM6.08574 13.9408L6.34443 11.9576C6.5581 11.9855 6.77686 12 7 12C7.22314 12 7.4419 11.9855 7.65557 11.9576L7.91427 13.9408C7.61504 13.9799 7.30987 14 7 14C6.69013 14 6.38496 13.9799 6.08574 13.9408ZM9.67951 13.4688L8.91341 11.6214C9.31881 11.4533 9.69815 11.2328 10.0428 10.968L11.2615 12.5538C10.7798 12.9239 10.2486 13.2328 9.67951 13.4688ZM12.5538 11.2615L10.968 10.0428C11.2328 9.69815 11.4533 9.31881 11.6214 8.91341L13.4688 9.67951C13.2328 10.2486 12.924 10.7798 12.5538 11.2615Z"/></svg>"##,
);
static RING: Icon = Icon::svg(
    "state-ring",
    r##"<svg width="14" height="14" viewBox="0 0 14 14" fill="currentColor"><rect x="1" y="1" width="12" height="12" rx="6" stroke="currentColor" stroke-width="1.5" fill="none"/></svg>"##,
);
static QUARTER: Icon = Icon::svg(
    "state-quarter",
    r##"<svg width="14" height="14" viewBox="0 0 14 14" fill="currentColor"><rect x="1" y="1" width="12" height="12" rx="6" stroke="currentColor" stroke-width="1.5" fill="none"/><path d="M 3.5,3.5 L 3.5,0 A 3.5,3.5 0 0,1 7,3.5 z" transform="translate(3.5,3.5)"/></svg>"##,
);
static HALF: Icon = Icon::svg(
    "state-half",
    r##"<svg width="14" height="14" viewBox="0 0 14 14" fill="currentColor"><rect x="1" y="1" width="12" height="12" rx="6" stroke="currentColor" stroke-width="1.5" fill="none"/><path d="M 3.5,3.5 L 3.5,0 A 3.5,3.5 0 0,1 3.5,7 z" transform="translate(3.5,3.5)"/></svg>"##,
);
static URGENT: Icon = Icon::svg(
    "priority-urgent",
    r##"<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><path d="M3 1C1.91067 1 1 1.91067 1 3V13C1 14.0893 1.91067 15 3 15H13C14.0893 15 15 14.0893 15 13V3C15 1.91067 14.0893 1 13 1H3ZM7 4L9 4L8.75391 8.99836H7.25L7 4ZM9 11C9 11.5523 8.55228 12 8 12C7.44772 12 7 11.5523 7 11C7 10.4477 7.44772 10 8 10C8.55228 10 9 10.4477 9 11Z"/></svg>"##,
);
static HIGH: Icon = Icon::svg(
    "priority-high",
    r##"<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><rect x="1.5" y="8" width="3" height="6" rx="1" fill-opacity="1"/><rect x="6.5" y="5" width="3" height="9" rx="1" fill-opacity="1"/><rect x="11.5" y="2" width="3" height="12" rx="1" fill-opacity="1"/></svg>"##,
);
static MEDIUM: Icon = Icon::svg(
    "priority-medium",
    r##"<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><rect x="1.5" y="8" width="3" height="6" rx="1" fill-opacity="1"/><rect x="6.5" y="5" width="3" height="9" rx="1" fill-opacity="1"/><rect x="11.5" y="2" width="3" height="12" rx="1" fill-opacity="0.25"/></svg>"##,
);
static LOW: Icon = Icon::svg(
    "priority-low",
    r##"<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><rect x="1.5" y="8" width="3" height="6" rx="1" fill-opacity="1"/><rect x="6.5" y="5" width="3" height="9" rx="1" fill-opacity="0.25"/><rect x="11.5" y="2" width="3" height="12" rx="1" fill-opacity="0.25"/></svg>"##,
);
static NO_PRIORITY: Icon = Icon::svg(
    "priority-none",
    r##"<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><rect x="1.5" y="7.25" width="3" height="1.5" rx="0.5"/><rect x="6.5" y="7.25" width="3" height="1.5" rx="0.5"/><rect x="11.5" y="7.25" width="3" height="1.5" rx="0.5"/></svg>"##,
);
