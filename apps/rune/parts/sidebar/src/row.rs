//! One task's row, and a draft's.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use rune::{Anim, Curve, Easing, El, Side, Transition, Tx, el, icon, row, text};
use ui_base::dray_core::store::{SessionIndexItem, SessionStatus};
use ui_base::icons::{PrMark, checks_running, hero, lucide, subtask_spinner};
use ui_base::kit::{At, Button, Look, Size, Variant, burst_confetti};
use ui_base::store::one_line;
use ui_base::store::order::Row;
use ui_base::store::time::{relative, same_day};
use ui_base::theme::over;
use ui_base::{Action, App, DraftRow, Page, faces, fade, radius, type_};

use crate::marks::{pull, running};
use crate::scope::server_of;
use crate::{State, keycap, menu, open_draft, settle, state};

/// Where the first rail runs, how far each level steps in, and how far an elbow
/// reaches before the title starts, all from the row's left edge.
const RAIL_X: f32 = 12.0;
const RAIL_STEP: f32 = 12.0;
/// Half a title's line.
const RAIL_CLEAR: f32 = 10.0;
const ELBOW: f32 = 10.0;
/// The mark's own slot, kept when empty so a title never shifts.
const SLOT: f32 = 8.0;
const HEIGHT: f32 = 28.0;
/// How long the pointer rests before a browser draws a `title`.
pub const TITLE: f64 = 0.5;

pub fn row_key(id: &str) -> String {
    format!("row/{id}")
}

pub fn draft_key(id: &str) -> String {
    format!("draft-row/{id}")
}

/// Tailwind's own transition: 150ms.
fn ease() -> Anim {
    Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0)).into()
}

/// Everything a row draws. It is redrawn when one of these moves and never
/// otherwise, so a value read any other way would go stale on it.
#[derive(Hash)]
pub struct Facts {
    id: String,
    title: String,
    depth: usize,
    guides: Vec<bool>,
    opens: bool,
    asking: bool,
    unread: bool,
    /// Its number, and what its glyph says.
    pull: Option<(u64, PrMark)>,
    /// A hidden subtask of its own is at work.
    kids: bool,
    active: bool,
    menu: bool,
    /// Dragged, wherever the pointer has taken it.
    held: bool,
    /// Under the pointer, or holding the keyboard: its buttons are up.
    reached: bool,
    /// Why its machine can't be asked anything.
    offline: Option<String>,
    checks: bool,
    working: bool,
    time: String,
    archived: bool,
    aside: bool,
    faded: bool,
    /// The number it answers to while the jump modifier is held.
    digit: Option<String>,
}

impl Facts {
    /// The row aloud: a button's name covers its marks, so it says them too, in
    /// the order they are drawn.
    fn said(&self, mark: Option<&str>) -> String {
        let end = match &self.offline {
            Some(reason) => reason,
            None if self.checks => "Checks running",
            None if self.working => "Working",
            None => &self.time,
        };
        let pull = self.pull.map(|(_, pr)| pr.label());
        let kids = self.kids.then_some("Subtasks working");
        let all = [mark, pull.as_deref(), kids, Some(&self.title), Some(end)];
        all.into_iter().flatten().collect::<Vec<_>>().join(", ")
    }
}

/// Where in the list a row is drawn.
#[derive(Clone, Copy)]
pub struct Spot {
    pub settled: bool,
    /// In the run of tasks set aside.
    pub aside: bool,
}

/// Why a path's machine can't be reached, or `None` while it can.
pub fn offline<'a>(app: &'a App, path: &str) -> Option<&'a str> {
    app.store.offline.get(server_of(path)).map(String::as_str)
}

pub fn facts(app: &App, r: &Row, working: &HashSet<String>, spot: Spot) -> Facts {
    let item: &SessionIndexItem = r.item;
    let (id, state) = (&item.session_id, state(app));
    let status = app.store.status(item);
    let pr = pull(app, item);
    let offline = offline(app, &item.cwd).map(String::from);
    let is = |held: &Option<String>| held.as_ref() == Some(id);
    Facts {
        depth: r.depth,
        guides: r.guides.clone(),
        opens: r.opens,
        asking: app.store.asking_below(id),
        unread: status == SessionStatus::Completed,
        pull: pr.map(|pr| (pr.number, PrMark::of(pr))),
        kids: !spot.settled && working.contains(id),
        // Not for a task open as a tab in its bot's row, where the bot is lit.
        active: app.nav.main() == Page::Task && is(&app.nav.session) && is(&app.row_owner()),
        menu: app.menu(&menu::id(id)).is_some(),
        held: ui_splits::session::is_held(app, id),
        reached: is(&state.hovered) || is(&state.focused),
        // Nothing refreshes a settled row's mark, and a spinner would claim something did.
        checks: !spot.settled && pr.is_some_and(running),
        working: status == SessionStatus::InProgress,
        time: relative(&item.modified, app.now),
        archived: item.archived,
        aside: !spot.settled && (spot.aside || item.aside),
        faded: offline.is_some() || (spot.settled && !same_day(&item.modified, app.now)),
        digit: app.jump_digit(id),
        title: one_line(&item.title),
        id: id.clone(),
        offline,
    }
}

/// A task's row, built again only when something on it has moved.
pub fn session(app: &App, facts: Facts) -> El {
    let look = app.look();
    let mut version = DefaultHasher::new();
    (look.version(), &facts).hash(&mut version);
    rune::memo(row_key(&facts.id), version.finish(), || draw(look, facts))
}

fn draw(look: &Look, f: Facts) -> El {
    let c = &look.c;
    let lit = f.reached || f.menu;
    // Something in flight stays in sight under the pointer; a time gives way.
    let live = f.offline.is_some() || f.checks || f.working;
    let ink = if f.active {
        c.foreground
    } else {
        fade(c.foreground, 0.8)
    };

    // Asking outranks unread: one is an agent standing still, the other is news that keeps.
    let mark = match (f.asking, f.unread) {
        (true, _) => Some((c.accent_command, "Waiting for you")),
        (_, true) => Some((c.accent_add, "Unread")),
        _ => None,
    };
    let slot = row()
        .w(SLOT)
        .items_center()
        .children(mark.map(|(ink, name)| el().size(2.0, 6.0).radius(1.0).fill(ink).role("img").label(name)));

    let rest = if f.active {
        1.0
    } else if f.aside {
        0.3
    } else if f.faded {
        0.5
    } else {
        1.0
    };
    // All but the opacity lands at once, so what comes and goes is a row down.
    let mut body = row()
        .grow(1.0)
        .min_w(0.0)
        .min_h(HEIGHT)
        .pr(2.0)
        .items_center()
        .instant_changes()
        .children(rails(look, &f))
        .child(slot);
    if f.depth > 0 {
        let own = RAIL_X + (f.depth - 1) as f32 * RAIL_STEP;
        body = body.child(el().key("elbow").w(own + ELBOW - SLOT));
    }
    body = body
        .children(f.pull.map(|(number, pr)| pull_mark(look, number, pr).key("pull")))
        .children(
            f.kids
                .then(|| subtask_spinner(look).key("kids").mr(4.0).help_delay(TITLE)),
        )
        .child(title(&f.title, ink, lit, live))
        .child(trail(look, &f, lit, live))
        .child(buttons(look, &f, lit, live));
    let name = f.said(mark.map(|(_, name)| name));
    let e = surface(look, row_key(&f.id), &name, f.active, f.menu || f.held)
        .pr(0.0)
        .opacity(if lit { 1.0 } else { rest })
        .opacity_motion(ease())
        .animated_changes()
        .transition(Transition::none())
        .frame_motion(Anim::INSTANT)
        .child(body);

    // A settled task is in no grid.
    let e = if f.archived {
        e
    } else {
        ui_splits::session::grip(e, f.id.clone(), f.title.clone())
    };
    let (press, hover, focus, point) = (f.id.clone(), f.id.clone(), f.id.clone(), f.id);
    e.on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::Open(press.clone()), tx))
        .on_hover_change(move |app: &mut App, on: bool, _: &mut Tx| {
            put(&mut app.part_mut::<State>().hovered, &hover, on);
            app.hovers(&hover, on);
        })
        .on_focus_within_change(move |app: &mut App, on: bool, tx: &mut Tx| {
            // A click leaves the focus here too, and must not hold the buttons up.
            put(&mut app.part_mut::<State>().focused, &focus, on && tx.focus_visible());
        })
        .on_secondary_press(move |app: &mut App, at: rune::PointerPress, _: &mut Tx| {
            menu::open(app, menu::id(&point), At::Point(at.x, at.y));
        })
}

/// Holds `id`, or lets it go where it is what is held.
fn put(held: &mut Option<String>, id: &str, on: bool) {
    if on {
        *held = Some(id.into());
    } else if held.as_deref() == Some(id) {
        *held = None;
    }
}

/// What a task's row and a draft's share: the box, its fills and its ring.
fn surface(look: &Look, key: String, name: &str, active: bool, menu: bool) -> El {
    let selected = look.sidebar_selected();
    let over = fade(selected, 0.5);
    let e = row()
        .key(key)
        .role("button")
        .label(name)
        .min_h(HEIGHT)
        .w_full()
        .pr(2.0)
        .items_center()
        .radius(radius::MD)
        .cursor(rune::Cursor::Pointer)
        .press_on_return()
        .focus_ring(2.0, 0.0, look.var("--sidebar-ring"));
    match (active, menu) {
        (true, _) => e.fill(selected),
        (_, true) => e.fill(over),
        _ => e.hover_fill(over).hover_motion(ease(), ease()),
    }
}

/// The title. Under the buttons it is cut short of them and fades out over the
/// last 16px, since the sidebar can be glass and no fill would match it.
fn title(title: &str, ink: rune::Color, lit: bool, live: bool) -> El {
    let words = text(title).font(type_::UI).color(ink);
    let holder = row().grow(1.0).min_w(0.0).items_center();
    if !lit {
        return holder.child(words.truncate());
    }
    let clear = if live { 48.0 } else { 24.0 };
    let cut = row().grow(1.0).min_w(0.0).mr(clear).clip_fade_x_linear(0.0, 16.0);
    holder.child(cut.child(words.nowrap()))
}

fn pull_mark(look: &Look, number: u64, pr: PrMark) -> El {
    row()
        .mr(4.0)
        .help(format!("Pull request #{number} · {}", pr.label().to_lowercase()))
        .help_delay(TITLE)
        .child(pr.icon(look, 14.0, 1.5))
}

/// The one thing at the row's end: why it is offline, then checks running, then
/// the orb, then when it last moved.
fn trail(look: &Look, f: &Facts, lit: bool, live: bool) -> El {
    let c = &look.c;
    let mark = if let Some(reason) = &f.offline {
        icon(&hero::SIGNAL_SLASH, 14.0)
            .color(c.muted_foreground)
            // On the orb's centre line: 14px against its 20, both flush right.
            .mr(3.0)
            .role("img")
            .label(reason.clone())
            .help(reason.clone())
            .help_delay(TITLE)
    } else if f.checks {
        checks_running(look, 14.0).mr(3.0)
    } else if f.working {
        faces::Orb::new(faces::OrbState::Working).label("Working").el(look)
    } else {
        text(f.time.clone()).font(type_::UI).color(c.muted_foreground)
    };
    let digit = f.digit.as_ref().map(|d| {
        row()
            .pin(None, Some(0.0), Some(0.0), Some(0.0))
            .items_center()
            .child(keycap(look, d))
    });
    row()
        .min_h(20.0)
        .items_center()
        .ml(8.0)
        // Unseen under a digit rather than gone, so the title beside it is not cut again.
        .child(
            row().opacity(if f.digit.is_some() { 0.0 } else { 1.0 }).child(
                row()
                    .opacity(if lit && !live { 0.0 } else { 1.0 })
                    .opacity_motion(ease())
                    .animated_changes()
                    .child(mark),
            ),
        )
        .children(digit)
}

/// More, and Settle or its undoing. Never Settle while it works: that would stop
/// the turn with nothing saying so.
fn buttons(look: &Look, f: &Facts, lit: bool, live: bool) -> El {
    let button = |what: &str, name: &str, icon| {
        Button::new(format!("row/{}/{what}", f.id))
            .name(name)
            .icon(icon)
            .variant(Variant::Ghost)
            .size(Size::IconXs)
    };
    let about = f.id.clone();
    let more_key = format!("row/{}/more", f.id);
    let more = button("more", "More", &lucide::ELLIPSIS)
        .muted()
        .build(look)
        // The right-click's own menu, opened under the button.
        .on_press(move |_: &mut App, tx: &mut Tx| {
            let about = about.clone();
            tx.read_layout(more_key.clone(), move |app: &mut App, at, _| {
                let Some([x, y, _, h]) = at else { return };
                menu::open(app, menu::id(&about), At::Point(x, y + h + 4.0));
            });
        });
    let archived = f.archived;
    let check = (archived || !f.working).then(|| {
        let e = match archived {
            true => button("settle", "Unsettle", &lucide::UNDO2),
            false => button("settle", "Settle", &lucide::CHECK).muted(),
        };
        let (id, key) = (f.id.clone(), format!("row/{}/settle", f.id));
        e.build(look)
            .checked(archived)
            .help(if archived { "Unsettle" } else { "Settle" })
            .help_side(Side::Bottom)
            .help_delay(0.6)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                if !archived {
                    // The button's own answer: its row is gone once the write lands.
                    tx.read_layout(key.clone(), |_: &mut App, at, _| {
                        at.into_iter().for_each(burst_confetti)
                    });
                }
                settle(app, &id, !archived, tx);
            })
    });
    row()
        .pin(None, Some(0.0), Some(if live { 26.0 } else { 2.0 }), Some(0.0))
        .items_center()
        .gap(2.0)
        .opacity(if lit { 1.0 } else { 0.0 })
        .opacity_motion(ease())
        .animated_changes()
        .child(more)
        .children(check)
}

/// The lines that tie a spawned task to what spawned it (`LineageRails.tsx`).
/// Opaque on glass too, or a joint where two meet would draw brighter than either.
fn rails(look: &Look, f: &Facts) -> Vec<El> {
    let ink = over(look.var("--sidebar-border"), over(look.c.frame, look.c.background));
    let line = |x: f32, top: f32, w: f32, h: f32| el().absolute(x, top).size(w, h).fill(ink).a11y_hidden();
    let mid = HEIGHT / 2.0;
    // A piece that carries on reaches over the 1px between rows, or the rail reads dashed.
    let through = HEIGHT + 1.0;
    let mut out = Vec::new();
    for (level, carries_on) in f.guides.iter().enumerate() {
        let x = RAIL_X + level as f32 * RAIL_STEP;
        let own = level + 1 == f.guides.len();
        if *carries_on || own {
            out.push(line(x, 0.0, 1.0, if *carries_on { through } else { mid }));
        }
        if own {
            out.push(line(x + 1.0, mid, ELBOW - 5.0, 1.0));
        }
    }
    if f.opens {
        // From under the title's first letter, which half a line of it clears.
        let from = mid + RAIL_CLEAR;
        out.push(line(RAIL_X + f.depth as f32 * RAIL_STEP, from, 1.0, through - from));
    }
    out
}

/// A saved task: its first line and when it was written. Nothing has run, so
/// there is no mark and nothing to press but the row.
pub fn draft(app: &App, draft: &DraftRow) -> El {
    let look = app.look();
    let c = &look.c;
    let id = &draft.id;
    let active = open_draft(app) == Some(id);
    let menu = app.menu(&menu::draft_id(id)).is_some();
    let ink = if active { c.foreground } else { fade(c.foreground, 0.8) };
    let name = one_line(&draft.title);
    let title = text(name.as_str()).font(type_::UI).color(ink).truncate();
    let when = text(relative(&draft.created, app.now));
    let (press, point) = (id.clone(), id.clone());
    surface(look, draft_key(id), &name, active, menu)
        .pl(8.0)
        .child(row().grow(1.0).min_w(0.0).child(title))
        .child(when.font(type_::UI).color(c.muted_foreground).ml(8.0))
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::OpenDraft(press.clone()), tx))
        .on_secondary_press(move |app: &mut App, at: rune::PointerPress, _: &mut Tx| {
            menu::open(app, menu::draft_id(&point), At::Point(at.x, at.y));
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_of_two_lines_is_one_on_its_row() {
        let mut app = crate::filter::tests::app();
        let item = app.store.sessions.iter_mut().find(|i| i.session_id == "idle");
        item.unwrap().title = "Fix the login\nand its test".into();
        let runs = crate::runs::runs(&app);
        let mut rows = runs.iter().flat_map(|run| run.rows());
        let row = rows.find(|r| r.item.session_id == "idle").expect("listed");
        let spot = Spot {
            settled: false,
            aside: false,
        };
        assert_eq!(
            facts(&app, row, &HashSet::new(), spot).title,
            "Fix the login and its test"
        );
    }
}
