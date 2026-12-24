//! Where a drop would land, over whatever is under it, and what is in hand.

use rune::{Anim, El, col, el, row, text};
use ui_base::kit::frame::split_host;
use ui_base::kit::{SHADOW_MD, popover_surface, shadows};
use ui_base::store::split::{EMPTY_VIEW, Region};
use ui_base::theme::fade;
use ui_base::{App, Page, radius, type_};
use ui_splits::panes::Side;
use ui_splits::{groups, session};

use crate::still;

/// The space a pane would take, solid at the edge: the pane the drop makes, and
/// a pane is a sharp box with no inset. None where the drop would do nothing.
pub fn drop_zone(app: &App, region: Region, label: Option<&str>) -> Option<El> {
    let label = label?;
    let look = app.look();
    let all = Some(0.0);
    let zone = still(el().key("drop-zone"));
    let zone = match region {
        Region::Center => zone.pin(all, all, all, all),
        Region::Top => zone.pin(all, all, all, None).h_frac(0.5),
        Region::Bottom => zone.pin(all, None, all, all).h_frac(0.5),
        Region::Left => zone.pin(all, all, None, all).w_frac(0.5),
        Region::Right => zone.pin(None, all, all, all).w_frac(0.5),
    };
    Some(
        zone.border(1.0, look.c.ring)
            .fill(fade(look.c.ring, 0.15))
            .center()
            .inert()
            .paint_order(1)
            .child(words(app, label)),
    )
}

fn words(app: &App, label: &str) -> El {
    text(label.to_string())
        .font(type_::medium(type_::UI))
        .color(app.look().c.foreground)
        .nowrap()
}

/// One chat alone in the main column, which a task can be dropped on.
pub fn single(app: &App, id: &str, chat: El) -> Option<El> {
    let hint = session::hint(app, id).filter(|_| groups::shown(app).is_none());
    let zone = hint.and_then(|(region, label)| drop_zone(app, region, label));
    let pane = col().key("chat-pane").w_full().h_full().min_h(0.0).min_w(0.0);
    let pane = pane.child_exit_motion(Anim::INSTANT);
    Some(session::target(app, id, pane).child(chat).children(zone))
}

/// The new task's column, where a task dropped just opens. Only a mark for the
/// drag to measure, and the zone over it: the page under it takes every press.
pub fn empty(app: &App) -> El {
    let hint = session::hint(app, EMPTY_VIEW);
    // Whatever the pointer's place on it: there is nothing to split.
    let zone = hint.and_then(|(_, label)| drop_zone(app, Region::Center, label));
    let over = el().w_full().h_full().inert().child_exit_motion(Anim::INSTANT);
    session::target(app, EMPTY_VIEW, over).children(zone)
}

/// The card a tab let go here would make, and the title of a task in hand.
pub fn overlay(app: &App) -> Option<El> {
    let drawn: Vec<El> = [tab_zone(app), ghost(app)].into_iter().flatten().collect();
    let all = Some(0.0);
    (!drawn.is_empty()).then(|| {
        el().key("splits-overlay")
            .pin(all, all, all, all)
            .inert()
            .child_exit_motion(Anim::INSTANT)
            .children(drawn)
    })
}

/// One of `cards + 1` equal columns, or of two for a new group, at the end it
/// would land: past the gap and with a card's corners.
fn tab_zone(app: &App) -> Option<El> {
    let panes = &ui_splits::of(app)?.panes;
    let row_id = crate::row_of(app).filter(|_| app.nav.main() == Page::Task)?;
    let hint = panes.hint.as_ref().filter(|h| h.row == row_id)?;
    let label = hint.label?;
    let cards = panes.lit_group(row_id).map_or(0, |g| g.keys.len());
    let [x, y, w, h] = split_host();
    let width = w / (cards.max(1) + 1) as f32;
    let gap = ui_splits::panes::GAP;
    let left = if hint.side == Side::Left {
        x
    } else {
        x + w - width + gap
    };
    let look = app.look();
    Some(
        still(row().key("tab-zone"))
            .absolute(left, y)
            .size((width - gap).max(0.0), h)
            .center()
            .radius(8.0)
            .border(1.0, look.c.ring)
            .fill(fade(look.c.ring, 0.15))
            .child(words(app, label)),
    )
}

/// The dragged row's title, following the pointer.
fn ghost(app: &App) -> Option<El> {
    let held = ui_splits::of(app)?.held.as_ref()?;
    let look = app.look();
    let title = text(held.title.clone())
        .font(type_::UI)
        .color(look.var("--popover-foreground"))
        .truncate();
    let box_ = still(row().key("session-ghost"))
        .absolute(held.at[0] + 12.0, held.at[1] + 12.0)
        .max_w(256.0)
        .px(10.0)
        .py(4.0)
        .radius(radius::MD)
        .border(1.0, look.c.hairline_strong)
        .border_layout()
        .child(title);
    Some(shadows(popover_surface(look, box_), SHADOW_MD))
}
