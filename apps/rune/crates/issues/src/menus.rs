//! The two writes a row offers, as two glyphs that open menus
//! (`components/IssueMenus.tsx`). One pair for every place that offers them.

use dray_core::issues::{IssuePriority, IssueState};
use rune::{El, HasPopup, Key, KeyEvent, Side, Tx, el};
use ui_base::App;
use ui_base::kit::{At, Entry, Item, Menu};
use ui_base::theme::radius;

use crate::marks::{priority_icon, priority_label, state_icon};
use crate::model::{IssueName, IssuePatch};
use crate::update_issue;

/// Urgent first, as Linear's menu has it, and "No priority" last: the thing
/// being cleared to.
pub const PRIORITIES: [IssuePriority; 5] = [
    IssuePriority::Urgent,
    IssuePriority::High,
    IssuePriority::Medium,
    IssuePriority::Low,
    IssuePriority::None,
];

/// How many rows get a number: one digit, so the tenth is the arrows' and the mouse's.
const NUMBERED: usize = 9;

/// Wider than the trigger, which is one glyph.
const WIDTH: f32 = 208.0;

struct Choice {
    glyph: El,
    label: String,
    checked: bool,
    patch: IssuePatch,
}

/// The issue's own team's statuses, in the tracker's order, behind the glyph
/// for the one it has. No statuses, no menu: one opening empty is worse.
///
/// `key` names this glyph apart from the same issue's elsewhere on screen.
///
/// Not for a row of a virtual list, which is built after the window has
/// gathered what floats: draw [`status_glyph`] there, and [`float_status`]
/// outside the list.
pub fn status_menu(app: &App, key: &str, issue: &IssueName, state: &IssueState, states: &[IssueState]) -> El {
    float_status(app, key, issue, state, states);
    status_glyph(app, key, state, states)
}

/// [`status_menu`]'s glyph alone.
pub fn status_glyph(app: &App, key: &str, state: &IssueState, states: &[IssueState]) -> El {
    let look = app.look();
    let color = Some(state.color.as_str());
    if states.is_empty() {
        return state_icon(look, state.kind, color, Some(&state.name));
    }
    let glyph = state_icon(look, state.kind, color, None);
    glyph_button(app, format!("{key}/status"), &format!("Status: {}", state.name), glyph)
}

/// [`status_menu`]'s menu alone, while it is open.
pub fn float_status(app: &App, key: &str, issue: &IssueName, state: &IssueState, states: &[IssueState]) {
    let look = app.look();
    float(app, &format!("{key}/status"), issue, || {
        let choice = |option: &IssueState| Choice {
            glyph: state_icon(look, option.kind, Some(&option.color), None),
            label: option.name.clone(),
            checked: option.id == state.id,
            patch: IssuePatch {
                state: Some(option.clone()),
                ..IssuePatch::default()
            },
        };
        states.iter().map(choice).collect()
    });
}

/// The five levels, behind the glyph for the one the issue has. As with
/// [`status_menu`], a virtual list's row wants the two halves.
pub fn priority_menu(app: &App, key: &str, issue: &IssueName, priority: IssuePriority) -> El {
    float_priority(app, key, issue, priority);
    priority_glyph(app, key, priority)
}

/// [`priority_menu`]'s glyph alone.
pub fn priority_glyph(app: &App, key: &str, priority: IssuePriority) -> El {
    let glyph = priority_icon(app.look(), priority);
    glyph_button(app, format!("{key}/priority"), priority_label(priority), glyph)
}

/// [`priority_menu`]'s menu alone, while it is open.
pub fn float_priority(app: &App, key: &str, issue: &IssueName, priority: IssuePriority) {
    let look = app.look();
    let ink = look.var("--accent-foreground");
    float(app, &format!("{key}/priority"), issue, || {
        let choice = |level: IssuePriority| Choice {
            glyph: match level {
                // The one mark whose colour is what it says keeps it on a lit row.
                IssuePriority::Urgent => priority_icon(look, level),
                _ => priority_icon(look, level).group_color(ink),
            },
            label: priority_label(level).into(),
            checked: level == priority,
            patch: IssuePatch {
                priority: Some(level),
                ..IssuePatch::default()
            },
        };
        PRIORITIES.into_iter().map(choice).collect()
    });
}

fn float(app: &App, id: &str, issue: &IssueName, choices: impl FnOnce() -> Vec<Choice>) {
    if app.menu(id).is_none() {
        return;
    }
    let entries = choices().into_iter().enumerate().map(|(i, choice)| {
        let (issue, patch) = (issue.clone(), choice.patch);
        let mut item = Item::new(choice.label)
            .lead(choice.glyph)
            .checkbox(choice.checked)
            .on_select(move |app: &mut App, _| update_issue(app, issue.clone(), patch.clone()));
        if i < NUMBERED {
            item = item.digit(i as u8 + 1);
        }
        Entry::Item(item)
    });
    let at = At::Key(id.to_string(), Side::Bottom);
    let menu = Menu::new(format!("{id}/menu"), at, entries.collect()).width(WIDTH);
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

/// The glyph. At rest it draws the mark and nothing else, since these are read
/// far more than changed; the pointer over it is where it admits to being a
/// control.
fn glyph_button(app: &App, id: String, label: &str, glyph: El) -> El {
    let look = app.look();
    let open = app.menu(&id).is_some();
    let below = id.clone();
    el().key(id.clone())
        .role("button")
        .label(label)
        .has_popup(HasPopup::Menu)
        .expanded(open)
        .focusable(true)
        // Pulled back out as margin, so the room to press doesn't move the row.
        .mx(-4.0)
        .my(-4.0)
        .padding(4.0)
        .radius(radius::MD)
        .hover_fill(look.var("--sidebar-accent"))
        .focus_ring(2.0, 0.0, look.var("--sidebar-ring"))
        .press_on_return()
        .on_key(move |app: &mut App, key: &KeyEvent, _: &mut Tx| {
            let down = key.key == Key::Down && app.menu(&below).is_none();
            if down {
                app.open_menu(below.clone(), At::Key(below.clone(), Side::Bottom));
            }
            down
        })
        .on_press(move |app: &mut App, _: &mut Tx| {
            let shut = app.menu(&id).is_none();
            app.menu = None;
            if shut {
                app.open_menu(id.clone(), At::Key(id.clone(), Side::Bottom));
            }
        })
        .child(glyph)
}
