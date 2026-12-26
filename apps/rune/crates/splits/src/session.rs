//! A task dragged by its row or its pane's header, and the panes it can be let
//! go on (`lib/dragSession.ts`).

use rune::{Cursor, Drag, El, Live, Phase, Tx};
use ui_base::store::split::{EMPTY_VIEW, Region};
use ui_base::{App, Page, View};

use crate::{Splits, groups};

/// How far the pointer moves before a press becomes a drag, so a click stays a click.
const THRESHOLD: f32 = 6.0;
/// How much of a pane's width or height, from each edge, is that edge's zone.
const EDGE: f32 = 0.25;

/// The pane under the pointer and where on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// [`EMPTY_VIEW`] is the column with no task open.
    pub session: String,
    pub region: Region,
}

/// A task in hand.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub session: String,
    pub title: String,
    /// The pointer, in window points.
    pub at: [f32; 2],
    pub over: Option<Target>,
}

/// Which of the five zones a point in a box falls in. The nearer edge wins a
/// corner; the middle is the centre.
pub fn region_at(x: f32, y: f32, w: f32, h: f32) -> Region {
    let (fx, fy) = (x / w, y / h);
    let (dx, dy) = (fx.min(1.0 - fx), fy.min(1.0 - fy));
    if dx >= EDGE && dy >= EDGE {
        Region::Center
    } else if dx < dy {
        if fx < 0.5 { Region::Left } else { Region::Right }
    } else if fy < 0.5 {
        Region::Top
    } else {
        Region::Bottom
    }
}

/// The panes on screen, by the task each shows.
fn targets(app: &App) -> Vec<String> {
    if app.nav.main() == Page::NewTask {
        let empty = app.new_task_view() == View::Chat && app.welcome_bot().is_none();
        return empty.then(|| EMPTY_VIEW.into()).into_iter().collect();
    }
    match groups::shown(app) {
        Some(grid) => grid.members().map(Into::into).collect(),
        None => app
            .nav
            .session
            .iter()
            .filter(|_| groups::on_chat(app))
            .cloned()
            .collect(),
    }
}

/// Marks a pane a task can be dropped on, where a drop lands on `session`.
pub fn target(app: &App, session: &str, e: El) -> El {
    let Some(state) = crate::of(app) else { return e };
    let mut targets = state.targets.borrow_mut();
    let rect = targets.entry(session.into()).or_insert_with(|| Live::new([0.0; 4]));
    e.drawn_rect_into(rect)
}

fn target_at(app: &App, [x, y]: [f32; 2]) -> Option<Target> {
    let rects = crate::of(app)?.targets.borrow();
    targets(app).into_iter().find_map(|session| {
        let [left, top, w, h] = rects.get(&session)?.get();
        let over = w > 0.0 && h > 0.0 && (left..left + w).contains(&x) && (top..top + h).contains(&y);
        over.then(|| Target {
            region: region_at(x - left, y - top, w, h),
            session,
        })
    })
}

/// Makes `e` what a task is dragged by, onto a pane of the main column. Its own
/// press still opens it, bar the one that ends a drag.
pub fn grip(e: El, session: impl Into<String>, title: impl Into<String>) -> El {
    let (session, title) = (session.into(), title.into());
    e.click_slop(THRESHOLD)
        .preserve_focus_on_press(true)
        .on_drag(move |app: &mut App, d: &mut Drag, tx: &mut Tx| match d.phase {
            Phase::Down => tx.live_only(),
            Phase::Move => {
                let live = app.part_mut::<Splits>().held.is_some();
                if !live && d.dx.hypot(d.dy) < THRESHOLD {
                    return tx.live_only();
                }
                // Everywhere until the release, whatever it is over.
                tx.set_cursor(Some(Cursor::Grabbing));
                let at = d.window_point();
                let over = target_at(app, at);
                app.part_mut::<Splits>().held = Some(Held {
                    session: session.clone(),
                    title: title.clone(),
                    at,
                    over,
                });
                tx.instant();
            }
            Phase::Up => {
                if app.part_mut::<Splits>().held.take().is_none() {
                    return tx.live_only();
                }
                tx.set_cursor(None);
                tx.instant();
                let over = target_at(app, d.window_point()).filter(|t| t.session != session);
                if let Some(over) = over.filter(|_| !d.cancelled()) {
                    groups::drop_on(app, &over, &session, tx);
                }
                // Rune's slop is per axis, so a short diagonal sends its click too.
                app.part_mut::<Splits>().dropped = Some(session.clone());
            }
        })
}

/// Whether `session` is the task in hand.
pub fn is_held(app: &App, session: &str) -> bool {
    crate::of(app).is_some_and(|s| s.held.as_ref().is_some_and(|h| h.session == session))
}

/// Whether this open is the click a drag of `session` ended in.
pub fn swallows(app: &mut App, session: &str) -> bool {
    let dropped = &mut app.part_mut::<Splits>().dropped;
    dropped.take_if(|d| d == session).is_some()
}

/// Where the task in hand would land on `session`'s pane, and what letting go there does.
pub fn hint(app: &App, session: &str) -> Option<(Region, Option<&'static str>)> {
    let held = crate::of(app)?.held.as_ref()?;
    let over = held.over.as_ref().filter(|t| t.session == session)?;
    Some((over.region, groups::label(app, over, &held.session)))
}
