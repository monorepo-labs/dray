//! Panes the reader can drag wider (`lib/resize.ts`, `ResizeHandle.tsx`).
//!
//! A pane is a [`Resizable`]: where its edge is asked to be, where it may be,
//! and where it is drawn. Whoever owns it gives it its key and bounds and calls
//! [`Resizable::tick`] from [`Part::tick`](crate::Part::tick), draws at
//! [`Resizable::shown`], and lays a [`handle`] over the edge.

use std::time::Duration;

use rune::{Cursor, Easing, El, Key, KeyEvent, Phase, Tx, el};

use crate::{App, Prefs};

/// How near the default a stored width or a key step has to land before it sticks there.
const SNAP_PX: f32 = 12.0;
/// How far a drag must pull from the default before the edge lets go of it.
pub const DETENT: f32 = 40.0;
/// The most the edge stretches toward the pointer while the default holds it.
pub const GIVE: f32 = 10.0;
/// How far one arrow press moves the edge.
const STEP_PX: f32 = 16.0;
/// A target moving further than this in a frame jumped rather than moved, and
/// is chased from rest rather than matched.
const JUMP_PX: f32 = 24.0;
/// How long what the rail has no room for takes to go, and to come back.
const RAIL_OUT_S: f32 = 0.1;
const RAIL_IN_S: f32 = 0.3;
/// How long the rail's own foot takes to go.
const FOOT_OUT_S: f32 = 0.2;
/// CSS's own `ease`.
const EASE: Easing = Easing::cubic(0.25, 0.1, 0.25, 1.0);
/// The handle straddles the edge: a 4px strip was too thin to find.
const HANDLE: f32 = 10.0;

/// The narrowest the chat column may be squeezed to by the panes beside it.
pub const CHAT_MIN: f32 = 360.0;

/// What a width is for: at rest (stored, keyed), mid-drag, the release that
/// ends one, or a drag the detent has already let go of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pull {
    Rest,
    Drag,
    Release,
    Follow,
}

/// The range a pane can occupy: everything but what the other panes hold
/// (`taken`) and what the chat keeps (`floor`). Its own minimum gives way to
/// that ceiling, or it would be drawn narrower than it says it is.
pub fn pane_bounds(min: f32, viewport: f32, taken: f32, floor: f32) -> (f32, f32) {
    let cap = (viewport - taken - floor).max(0.0);
    (min.min(cap), cap)
}

/// Where a pane's edge lands: clamped to its range, and held at `snap_to` near
/// it. With a `rail`, a width under halfway to it lands on it, and one above
/// holds at the floor.
pub fn snap_width(raw: f32, (min, max): (f32, f32), snap_to: f32, rail: Option<f32>, pull: Pull) -> f32 {
    if let Some(rail) = rail {
        let rail = rail.min(max);
        if raw < (rail + min) / 2.0 {
            return rail;
        }
    }
    let within = |n: f32| n.min(max).max(min);
    let clamped = within(raw);
    let target = within(snap_to);
    let off = raw - target;
    match pull {
        Pull::Follow => clamped,
        Pull::Rest if (clamped - target).abs() < SNAP_PX => target,
        Pull::Rest => clamped,
        _ if off.abs() >= DETENT => clamped,
        // tanh gives most of the stretch early and stiffens toward the break.
        Pull::Drag => within((target + GIVE * (1.5 * off / DETENT).tanh()).round()),
        Pull::Release => target,
    }
}

/// The snap's spring, critically damped: settles in about a quarter second.
const STIFFNESS: f64 = 520.0;
/// A fixed step, so the spring feels the same at 60Hz and 120Hz.
const STEP_S: f64 = 1.0 / 240.0;

/// One frame of the spring: `x` at speed `v` chasing `t`, which moves at `vt`
/// px/s, over `dt` seconds. A step that reaches or crosses the target lands on
/// it and ends the frame there; one starting on it counts, or the steps after a
/// landing walk straight past.
pub fn spring_frame(mut x: f64, mut v: f64, t: f64, vt: f64, dt: f64) -> (f64, f64) {
    let damping = 2.0 * STIFFNESS.sqrt();
    let mut left = dt;
    while left > 0.0 {
        let h = STEP_S.min(left);
        let before = x - t;
        v += (-STIFFNESS * before - damping * (v - vt)) * h;
        x += v * h;
        if if before == 0.0 { x != t } else { before * (x - t) <= 0.0 } {
            return (t, vt);
        }
        left -= STEP_S;
    }
    (x, v)
}

/// The width held by the panes ahead of `me` in `widths`: what it cannot have.
/// A pane yields to those ahead of it and to none behind, or a pair too wide for
/// the window never settles. `None` is a pane on another row, yielding to all.
pub fn taken_by(widths: &[Option<f32>], me: Option<usize>) -> f32 {
    widths[..me.unwrap_or(widths.len())].iter().flatten().sum()
}

/// Which edge of the pane the handle sits on. Dragging away from the pane widens it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
}

/// A snap while its spring runs: onto or off the rail, or into or out of the default's hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snap {
    ToRail,
    FromRail,
    Detent,
}

#[derive(Clone, Copy, Debug)]
struct Press {
    width: f32,
    /// The pointer's last width, or `None` for a press that has not moved.
    raw: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
struct Spring {
    x: f64,
    v: f64,
    prev: f64,
    chased: f64,
    snap: Snap,
    /// When that snap began: one turned about begins again.
    began: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Zone {
    Rail,
    Detent,
    Free,
}

/// A pane whose edge the reader drags, with its width remembered.
#[derive(Clone, Debug)]
pub struct Resizable {
    pub label: &'static str,
    pub edge: Edge,
    /// Drawn at the default while on the rail, the stored width untouched: for a
    /// moment that needs the full pane, like the sidebar's search field.
    pub widen: bool,
    initial: f32,
    min: f32,
    rail: Option<f32>,
    /// Where the width is kept. Moves under the pane: the right panel's is per session.
    key: String,
    stored: f32,
    bounds: (f32, f32),
    press: Option<Press>,
    /// A drag, and whether the default's hold has let go of it yet.
    drag: Option<Pull>,
    last: Option<f32>,
    spring: Option<Spring>,
}

impl Resizable {
    pub const fn new(label: &'static str, edge: Edge, initial: f32, min: f32) -> Resizable {
        Resizable {
            label,
            edge,
            widen: false,
            initial,
            min,
            rail: None,
            key: String::new(),
            stored: initial,
            bounds: (min, f32::MAX),
            press: None,
            drag: None,
            last: None,
            spring: None,
        }
    }

    /// A width below the minimum that the pane snaps to, its icon-only form.
    pub const fn rail(mut self, rail: f32) -> Self {
        self.rail = Some(rail);
        self
    }

    /// Reads the width kept under `key`, where that is not the one held.
    pub fn read(&mut self, prefs: &Prefs, key: &str) {
        if self.key != key {
            self.key = key.into();
            self.stored = prefs.f32(key).unwrap_or(self.initial);
        }
    }

    /// What it may be now: see [`pane_bounds`].
    pub fn bound(&mut self, viewport: f32, taken: f32, floor: f32) {
        self.bounds = pane_bounds(self.min, viewport, taken, floor);
    }

    fn clamp(&self, raw: f32, pull: Pull) -> f32 {
        snap_width(raw, self.bounds, self.initial, self.rail, pull)
    }

    /// The width asked for, as the bounds allow it.
    pub fn held(&self) -> f32 {
        self.clamp(self.stored, self.drag.unwrap_or(Pull::Rest))
    }

    /// Where the edge is going: [`held`](Self::held), bar a rail opened out.
    pub fn width(&self) -> f32 {
        let held = self.held();
        if self.widen && Some(held) == self.rail {
            return self.clamp(self.initial, Pull::Rest);
        }
        held
    }

    /// What it is drawn at this frame, a spring's own place while one runs.
    pub fn shown(&self) -> f32 {
        match (&self.spring, self.last) {
            (Some(spring), _) => spring.x.round() as f32,
            // Before the first tick, or before the one that starts a spring.
            (None, last) => last.unwrap_or_else(|| self.width()),
        }
    }

    /// [`shown`](Self::shown), or what `prefs` keep for it where nothing has ticked it yet.
    pub fn drawn(&self, prefs: &Prefs, key: &str, widen: bool) -> f32 {
        if self.last.is_some() {
            return self.shown();
        }
        let mut pane = self.clone();
        pane.read(prefs, key);
        pane.widen = widen;
        pane.width()
    }

    /// The snap a running spring is making.
    pub fn snap(&self) -> Option<Snap> {
        self.spring.map(|s| s.snap)
    }

    /// How strongly what the rail has no room for is drawn, while a snap onto or
    /// off it runs. `None` at rest, where it is whole or gone.
    pub fn folding(&self) -> Option<f32> {
        let spring = self.spring?;
        let age = (spring.prev - spring.began) as f32;
        match spring.snap {
            Snap::ToRail => Some(1.0 - Easing::cubic(0.4, 0.0, 0.2, 1.0).eval((age / RAIL_OUT_S).min(1.0))),
            Snap::FromRail => Some(EASE.eval((age / RAIL_IN_S).min(1.0))),
            Snap::Detent => None,
        }
    }

    /// How strongly the rail's foot is still drawn as the pane opens out.
    pub fn leaving(&self) -> Option<f32> {
        let spring = self.spring.filter(|s| s.snap == Snap::FromRail)?;
        let age = (spring.prev - spring.began) as f32;
        Some(1.0 - EASE.eval((age / FOOT_OUT_S).min(1.0)))
    }

    pub fn dragging(&self) -> bool {
        self.press.is_some()
    }

    fn zone(&self, width: f32) -> Zone {
        if Some(width) == self.rail {
            Zone::Rail
        } else if (width - self.clamp(self.initial, Pull::Rest)).abs() <= GIVE {
            Zone::Detent
        } else {
            Zone::Free
        }
    }

    /// One frame at `now` seconds. True while a spring wants another. Every jump
    /// the pointer did not make springs; a drag in open range follows it with no lag.
    pub fn tick(&mut self, now: f64, reduced_motion: bool) -> bool {
        let width = self.width();
        let last = self.last.replace(width).unwrap_or(width);
        if last != width {
            let (a, b) = (self.zone(last), self.zone(width));
            let snap = match (a, b) {
                (_, Zone::Rail) => Snap::ToRail,
                (Zone::Rail, _) => Snap::FromRail,
                _ => Snap::Detent,
            };
            if a == Zone::Detent && b == Zone::Free && self.drag == Some(Pull::Drag) {
                self.drag = Some(Pull::Follow);
            }
            if reduced_motion {
                self.spring = None;
            } else if let Some(spring) = &mut self.spring {
                if a != b && (a == Zone::Rail || b == Zone::Rail) {
                    (spring.snap, spring.began) = (snap, now);
                }
            } else if a != b || (a == Zone::Detent && self.drag.is_none()) {
                self.spring = Some(Spring {
                    x: last as f64,
                    v: 0.0,
                    prev: now,
                    chased: width as f64,
                    snap,
                    began: now,
                });
                return true;
            }
        }
        let Some(spring) = &mut self.spring else { return false };
        let dt = (now - spring.prev).clamp(0.0, 1.0 / 30.0);
        spring.prev = now;
        let t = width as f64;
        let jumped = (t - spring.chased).abs() > JUMP_PX as f64 || dt == 0.0;
        let vt = if jumped { 0.0 } else { (t - spring.chased) / dt };
        spring.chased = t;
        (spring.x, spring.v) = spring_frame(spring.x, spring.v, t, vt, dt);
        // Ends only once it has caught the target, so handing back to the pointer never jumps.
        let near = if vt == 0.0 { 1.5 } else { 3.0 };
        if (spring.x - t).abs() < near && (spring.v - vt).abs() < 100.0 {
            self.spring = None;
        }
        self.spring.is_some()
    }

    /// Where it is going, at once.
    fn land(&mut self) {
        (self.last, self.spring) = (None, None);
    }

    /// Off the screen for good: what it draws next starts where it is, with no spring.
    fn unmount(&mut self) {
        (self.last, self.spring, self.press, self.drag) = (None, None, None, None);
    }

    /// The pointer took the handle.
    pub fn press(&mut self) {
        self.press = Some(Press {
            width: self.width(),
            raw: None,
        });
    }

    /// The pointer is `dx` right of where it took the handle.
    pub fn pull(&mut self, dx: f32) {
        let def = self.clamp(self.initial, Pull::Rest);
        let Some(press) = &mut self.press else { return };
        let moved = if self.edge == Edge::Right { dx } else { -dx };
        let raw = press.width + moved;
        // Out of the rail stops at the default: going wider is a second drag.
        let raw = if Some(press.width) == self.rail {
            raw.min(def)
        } else {
            raw
        };
        press.raw = Some(raw);
        self.stored = raw;
        self.drag.get_or_insert(Pull::Drag);
    }

    /// Ends a drag however it stopped, and answers the width to keep. A press
    /// with no move is not a drag, and must not pull a saved width in.
    pub fn release(&mut self) -> Option<f32> {
        let raw = self.press.take()?.raw?;
        let free = self.drag.take() == Some(Pull::Follow);
        self.stored = self.clamp(raw, if free { Pull::Rest } else { Pull::Release });
        Some(self.stored)
    }

    /// Back to the default, answering the width to keep.
    pub fn reset(&mut self) -> f32 {
        self.stored = self.clamp(self.initial, Pull::Rest);
        self.stored
    }

    /// An arrow widens or narrows, Home resets. `None` for any other key.
    pub fn step(&mut self, key: &Key) -> Option<f32> {
        let right = match key {
            Key::Home => return Some(self.reset()),
            Key::Right => true,
            Key::Left => false,
            _ => return None,
        };
        let wider = right == (self.edge == Edge::Right);
        let width = self.width();
        self.stored = match self.rail {
            // One press either way between the floor and the rail: a step never
            // crosses the halfway line the pointer snaps on.
            Some(rail) if width == rail && wider => self.clamp(self.bounds.0, Pull::Rest),
            Some(rail) if width == rail => rail,
            Some(rail) if width == self.bounds.0 && !wider => self.clamp(rail, Pull::Rest),
            _ => self.clamp(width + if wider { STEP_PX } else { -STEP_PX }, Pull::Rest),
        };
        Some(self.stored)
    }
}

/// The strip over a pane's edge that drags it: a child of the pane, which `get`
/// finds again in a handler. No hover fill, since the pane already draws an edge
/// there; the cursor says it, and the focus fill is its keyboard twin.
pub fn handle(app: &App, pane: &Resizable, get: fn(&mut App) -> &mut Resizable) -> El {
    let keep = move |app: &mut App, width: Option<f32>| {
        if let Some(width) = width {
            let key = get(app).key.clone();
            app.prefs.set(&key, width);
        }
    };
    let (left, right) = match pane.edge {
        Edge::Left => (Some(-HANDLE / 2.0), None),
        Edge::Right => (None, Some(-HANDLE / 2.0)),
    };
    el().key(format!("resize/{}", pane.label))
        .pin(left, Some(0.0), right, Some(0.0))
        .w(HANDLE)
        .paint_order(10)
        .hit()
        .cursor(Cursor::ResizeColumn)
        .no_window_drag()
        .role("separator")
        .label(pane.label)
        .range_value(
            pane.width().into(),
            pane.rail.unwrap_or(pane.bounds.0).into(),
            pane.bounds.1.into(),
        )
        .focusable(true)
        // A drag leaves the keyboard where it was. Tab still reaches the handle.
        .preserve_focus_on_press(true)
        .no_focus_ring()
        .focus_fill(app.look().c.ring)
        .on_drag(move |app: &mut App, drag, tx| match drag.phase {
            Phase::Down => {
                get(app).press();
                // Everywhere until the release: the pointer outruns the strip.
                tx.set_cursor(Some(Cursor::ResizeColumn));
            }
            Phase::Move => {
                get(app).pull(drag.dx);
                // Leaving the window drops it.
                tx.set_cursor(Some(Cursor::ResizeColumn));
            }
            Phase::Up => {
                tx.set_cursor(None);
                let width = get(app).release();
                // Whatever the second press moved, as a browser's `dblclick` has it.
                let width = if drag.clicks == 2 && !drag.cancelled {
                    Some(get(app).reset())
                } else {
                    width
                };
                keep(app, width);
            }
        })
        .on_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
            let width = get(app).step(&key.key);
            keep(app, width);
            if width.is_some() {
                tx.instant();
            }
            width.is_some()
        })
}

/// The panes either side of the chat, and what the chat keeps between them.
#[derive(Clone, Debug)]
pub struct Panes {
    pub sidebar: Resizable,
    pub panel: Resizable,
    /// What the main column keeps whatever is dragged: [`CHAT_MIN`], plus the
    /// crew's width where it stands beside the chat, and nothing for the chat's
    /// share in a split, whose panes are small on purpose.
    pub chat_floor: f32,
    /// What was on screen last, and what the chat kept: a pane that opens, shuts or
    /// is another task's lands beside the rest, where a drag springs.
    laid: Option<(bool, Option<(String, bool)>, f32)>,
    /// The main card's share of the width among split cards, and its floor there.
    pub share: (f32, f32),
}

impl Default for Panes {
    fn default() -> Panes {
        use ui_theme::shell::{PANEL_DEFAULT, PANEL_MIN, SIDEBAR_DEFAULT, SIDEBAR_MIN, SIDEBAR_RAIL};
        Panes {
            sidebar: Resizable::new("Resize the sidebar", Edge::Right, SIDEBAR_DEFAULT, SIDEBAR_MIN).rail(SIDEBAR_RAIL),
            panel: Resizable::new("Resize the panel", Edge::Left, PANEL_DEFAULT, PANEL_MIN),
            chat_floor: CHAT_MIN,
            laid: None,
            share: (1.0, 0.0),
        }
    }
}

impl Panes {
    /// One frame of both, each with the key its width is kept under and whether
    /// it is on screen: one that is not holds no width another could have, but
    /// still follows its key, or it would spring from the last session's on
    /// opening. `None` is a page with no panel at all, whose next one starts at
    /// its own width. The sidebar goes first: it is a width set once, where the
    /// panel is the one dragged about. True where either moved.
    pub fn tick(
        &mut self,
        prefs: &Prefs,
        facts: crate::WindowFacts,
        (sidebar, panel): ((&str, bool), Option<(&str, bool)>),
        now: f64,
        tx: &mut Tx,
    ) -> bool {
        let was = (self.sidebar.shown(), self.panel.shown());
        let laid = (sidebar.1, panel.map(|(key, on)| (key.to_string(), on)), self.chat_floor);
        let relaid = self.laid.as_ref() != Some(&laid);
        self.laid = Some(laid);
        let mut widths = [None, None];
        let mut moving = false;
        for (at, (pane, state)) in [(&mut self.sidebar, Some(sidebar)), (&mut self.panel, panel)]
            .into_iter()
            .enumerate()
        {
            let Some((key, on_screen)) = state else {
                pane.unmount();
                continue;
            };
            pane.read(prefs, key);
            pane.bound(facts.size.0, taken_by(&widths, Some(at)), self.chat_floor);
            if relaid {
                pane.land();
            }
            moving |= pane.tick(now, facts.reduced_motion);
            widths[at] = on_screen.then(|| pane.shown());
        }
        if moving {
            tx.wake_after(Duration::ZERO);
        }
        was != (self.sidebar.shown(), self.panel.shown())
    }
}

#[cfg(test)]
#[path = "resize_tests.rs"]
mod tests;
