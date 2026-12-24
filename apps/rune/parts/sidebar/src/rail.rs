//! The sidebar at 56px: the same strip, bots and runs, as icons (`RailTask`,
//! and the rail half of `Sidebar`).

use rune::{Anim, Curve, Easing, El, LoopSpec, Side, Tx, col, el, row};
use ui_base::dray_core::store::SessionStatus;
use ui_base::icons::hero;
use ui_base::kit::{At, Button, Size, TRANSITION, Tip, Variant};
use ui_base::shell::SIDEBAR_RAIL;
use ui_base::store::one_line;
use ui_base::store::order::{Row, Stage};
use ui_base::store::time::same_day;
use ui_base::theme::Theme;
use ui_base::{Action, App, DraftRow, Page, Place, Shortcut, fade, hint, radius};

use crate::list::{limited, scrolled};
use crate::row::{draft_key, offline, row_key};
use crate::runs::{Run, settled_shown};
use crate::scope::Scope;
use crate::{filter, keycap, menu, open_draft, pressable};

const DOT: f32 = 8.0;
/// CSS's own `ease`, for the foot.
const SLIDE: Anim = Anim::new(Curve::tween(0.2, Easing::cubic(0.25, 0.1, 0.25, 1.0)));

/// Everything under the bots.
pub fn below(app: &App) -> Vec<El> {
    let scope = Scope::of(app);
    let band = filter::shown(app, &scope).then(|| {
        row()
            .key("header")
            .pt(16.0)
            .px(8.0)
            .justify_center()
            .child(filter::rail_band(app, &scope))
    });
    band.into_iter()
        .chain([tasks(app)])
        .chain(app.draw(Place::SidebarFoot))
        .chain([foot(app, &scope)])
        .collect()
}

/// The list's own runs, one dot a row: no headings and no lineage, the break
/// between runs is the grouping.
fn tasks(app: &App) -> El {
    let settled = settled_shown(app);
    let (runs, more) = limited(app);
    let mut dots = scrolled(app, more).pt(4.0);
    for (i, run) in runs.iter().enumerate() {
        if i > 0 {
            dots = dots.child(el().key(format!("gap/{}", run.key())).h(16.0));
        }
        let aside = matches!(run, Run::Stage(Stage::Aside, _));
        dots = dots
            .children(run.rows().iter().map(|r| task(app, r, settled, aside)))
            .children(run.drafts().iter().map(|d| draft(app, d)));
    }
    dots
}

fn task(app: &App, r: &Row, settled: bool, aside: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let item = r.item;
    let id = item.session_id.clone();
    let gone = offline(app, &item.cwd).is_some();
    // Its last status is all a dropped server left, so the dot claims no work.
    let status = match app.store.status(item) {
        SessionStatus::InProgress if gone => SessionStatus::Idle,
        status => status,
    };
    let asking = app.store.asking_below(&id);
    let on = app.nav.main() == Page::Task && app.nav.session.as_ref() == Some(&id);
    let active = on && app.row_owner().as_ref() == Some(&id);
    let open = app.menu(&menu::id(&id)).is_some();
    // An asking agent has stopped, so it keeps its yellow mark and no shimmer.
    let working = status == SessionStatus::InProgress && !asking;

    let quiet = c.muted_foreground;
    let mut dot = el().size(DOT, DOT).radius(DOT / 2.0).role("img");
    dot = if asking {
        dot.fill(c.accent_command).label("Waiting for you")
    } else if status == SessionStatus::Completed {
        dot.fill(c.accent_add).label("Unread")
    } else if working {
        dot.fill(fade(quiet, 0.6))
            .group_fill(quiet)
            .group_motion(TRANSITION, TRANSITION)
            .label("Working")
    } else if !active {
        dot.fill(fade(quiet, 0.6))
            .group_fill(quiet)
            .group_motion(TRANSITION, TRANSITION)
    } else {
        dot.fill(fade(c.foreground, 0.7))
    };
    if working {
        dot = dot.clip_rounded(DOT / 2.0).child(shimmer(look));
    }

    let dim = if !settled && (aside || item.aside) {
        0.3
    } else if gone || (settled && !same_day(&item.modified, app.now)) {
        0.5
    } else {
        1.0
    };
    let digit = app.jump_digit(&id);
    let mut mark = match &digit {
        Some(digit) => keycap(look, digit),
        None => dot,
    };
    if dim < 1.0 && !active && !open {
        mark = mark.group_opacity(dim, 1.0);
    }
    let (press, warm) = (id.clone(), id.clone());
    slot(app, row_key(&id), &one_line(&item.title), active, open, mark)
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::Open(press.clone()), tx))
        .on_hover_change(move |app: &mut App, on: bool, _: &mut Tx| app.hovers(&warm, on))
        .on_secondary_press(move |app: &mut App, at: rune::PointerPress, _: &mut Tx| {
            menu::open(app, menu::id(&id), At::Point(at.x, at.y));
        })
}

/// A saved task (`RailDraft`): nothing has run, so its dot has no state to say.
fn draft(app: &App, draft: &DraftRow) -> El {
    let c = &app.look().c;
    let id = draft.id.clone();
    let active = open_draft(app) == Some(&id);
    let open = app.menu(&menu::draft_id(&id)).is_some();
    let dot = el().size(DOT, DOT).radius(DOT / 2.0);
    let dot = match active {
        true => dot.fill(fade(c.foreground, 0.7)),
        false => dot
            .fill(fade(c.muted_foreground, 0.6))
            .group_fill(c.muted_foreground)
            .group_motion(TRANSITION, TRANSITION),
    };
    let press = id.clone();
    slot(app, draft_key(&id), &one_line(&draft.title), active, open, dot)
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::OpenDraft(press.clone()), tx))
        .on_secondary_press(move |app: &mut App, at: rune::PointerPress, _: &mut Tx| {
            menu::open(app, menu::draft_id(&id), At::Point(at.x, at.y));
        })
}

/// The square a dot sits in, named on hover.
fn slot(app: &App, key: String, title: &str, active: bool, open: bool, mark: El) -> El {
    let accent = app.look().sidebar_selected();
    let e = row()
        .key(key)
        .role("button")
        .label(title)
        .hover_group_pointer()
        .h(32.0)
        .w_full()
        .center()
        .radius(radius::MD)
        .cursor(rune::Cursor::Pointer)
        .child(mark)
        .help(title)
        .help_side(Side::Right);
    let e = if active {
        e.fill(accent)
    } else {
        let rest = if open {
            fade(accent, 0.5)
        } else {
            rune::Color::TRANSPARENT
        };
        e.fill(rest)
            .hover_fill(fade(accent, 0.5))
            .hover_motion(TRANSITION, TRANSITION)
    };
    pressable(app, e)
}

/// `shimmer-mask`: a band of light crossing the dot. Its mask is twice the
/// dot's width and moves four of them in two seconds, so one passes a second.
fn shimmer(look: &Theme) -> El {
    const TILE: f32 = DOT * 2.0;
    const BAND: f32 = TILE * 0.3;
    let across = TILE / BAND;
    el().absolute(-DOT / 2.0 - BAND / 2.0, 0.0)
        .size(BAND, DOT)
        .fill(look.c.foreground)
        .mask_linear(std::f32::consts::FRAC_PI_2, [(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)])
        .looping(LoopSpec::slide(1.0, [0.0, 0.0], [across, 0.0]).easing(rune::Easing::LINEAR))
}

/// The cards' buttons, the space and the gear. It slides in once the sidebar has
/// folded and back out over the opening one's foot, so it is there, unseen, for as
/// long as either runs: nothing in the window's frame may fade in as it mounts.
pub fn foot(app: &App, scope: &Scope) -> El {
    let look = app.look();
    let gear = Button::new("settings")
        .name("Settings")
        .icon(&hero::COG6_TOOTH)
        .icon_size(16.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(look)
        .on_press(|app: &mut App, tx: &mut Tx| app.act(Action::Go(Page::Settings), tx));
    let caps = hint(app, &[Shortcut::Settings]);
    let gear = app.tip("settings", gear, Tip::new("Settings").keys(caps).side(Side::Right));
    let up = app.rail();
    let cards = up.then(|| app.draw_all(Place::RailFoot));
    let foot = col()
        .key("rail/foot")
        .items_center()
        .gap(2.0)
        .pb(12.0)
        .children(cards.into_iter().flatten())
        .children(filter::rail_spaces(app, scope))
        .child(gear)
        .animated_changes()
        .frame_motion(Anim::INSTANT)
        .opacity_motion(SLIDE)
        .offset_motion(SLIDE);
    if up {
        return foot;
    }
    // On the edge's own clock: a drag's commits land every change at once.
    let left = app.panes.sidebar.leaving().unwrap_or(0.0);
    foot.opacity(left)
        .offset(0.0, 12.0 * (1.0 - left))
        .inert()
        .a11y_hidden()
        .pin(Some(0.0), None, None, Some(0.0))
        .w(SIDEBAR_RAIL)
}
