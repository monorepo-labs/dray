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
pub fn status_menu(app: &App, key: &str, issue: &IssueName, state: &IssueState, states: &[IssueState]) -> El {
    let look = app.look();
    let color = Some(state.color.as_str());
    if states.is_empty() {
        return state_icon(look, state.kind, color, Some(&state.name));
    }
    glyph_menu(
        app,
        format!("{key}/status"),
        issue,
        &format!("Status: {}", state.name),
        state_icon(look, state.kind, color, None),
        || {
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
        },
    )
}

/// The five levels, behind the glyph for the one the issue has.
pub fn priority_menu(app: &App, key: &str, issue: &IssueName, priority: IssuePriority) -> El {
    let look = app.look();
    let ink = look.var("--accent-foreground");
    glyph_menu(
        app,
        format!("{key}/priority"),
        issue,
        priority_label(priority),
        priority_icon(look, priority),
        || {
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
        },
    )
}

/// The glyph, and its menu while that is open. At rest it draws the mark and
/// nothing else, since these are read far more than changed; the pointer over
/// it is where it admits to being a control.
fn glyph_menu(
    app: &App,
    id: String,
    issue: &IssueName,
    label: &str,
    glyph: El,
    choices: impl FnOnce() -> Vec<Choice>,
) -> El {
    let look = app.look();
    let open = app.menu(&id).is_some();
    if open {
        let entries = choices().into_iter().enumerate().map(|(i, choice)| {
            let (issue, patch) = (issue.clone(), choice.patch);
            let mut item = Item::new(choice.label)
                .mark(choice.glyph)
                .checked(choice.checked)
                .on_select(move |app: &mut App, _| update_issue(app, issue.clone(), patch.clone()));
            if i < NUMBERED {
                item = item.digit(i as u8 + 1);
            }
            Entry::Item(item)
        });
        let menu = Menu::new(
            format!("{id}/menu"),
            At::Key(id.clone(), Side::Bottom),
            entries.collect(),
        )
        .width(WIDTH);
        app.float(|layer| menu.build(look, layer, |app: &mut App, _| app.menu = None));
    }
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
