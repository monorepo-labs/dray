use rune::{Align, BoolHandler, El, Key, KeyEvent, Side, Transition, Tx, Vec2, col, row, text};
use ui_theme::{radius, type_};

use crate::keys::shortcut_keys;
use crate::{ANIMATE, Caps, Layer, Look, SHADOW_XS, popover_surface, shadows};

/// The gap between a tooltip and what it names.
const GAP: f32 = 6.0;
/// Radix's `skipDelayDuration`: how soon after one shuts the next needs no delay.
const WARM: f64 = 0.3;
/// A move and the hover it makes come in one go, the move first.
const TOGETHER: f64 = 0.05;

/// Which tooltip is up. The app holds one, so there is only ever one.
///
/// Radix's rules: it opens on hover or on focus the keyboard gave, closes on
/// leaving, blur, a press or Escape, and once closed under the pointer stays
/// closed until the pointer has left and moved over it again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tips {
    key: String,
    over: bool,
    /// The pointer is on the tooltip itself, or crossing to it.
    inside: bool,
    focus: bool,
    spent: bool,
    /// The pointer left while it was spent. A menu shutting puts a still pointer
    /// back on the control it covered, and only a move opens a tooltip.
    left: bool,
    /// When a delayed one opens, on [`Tx::clock`].
    due: Option<f64>,
    /// When the last one shut, on the same clock.
    shut: Option<f64>,
    came: Came,
    /// A button is down on the control. Rune tells of its release as a move first.
    held: bool,
}

/// The last move over a control with a tooltip: when, and over which, since one
/// can hold another.
#[derive(Clone, Debug, Default, PartialEq)]
struct Came {
    at: f64,
    over: Vec<String>,
}

impl Tips {
    /// Whether `key`'s tooltip is up.
    pub fn is_open(&self, key: &str) -> bool {
        self.key == key && !self.spent && self.due.is_none() && (self.over || self.inside || self.focus)
    }

    fn up(&self) -> bool {
        self.is_open(&self.key)
    }

    /// Whether a delayed one would open at once: another is up, or just was.
    pub fn warm(&self, clock: f64) -> bool {
        self.up() || self.shut.is_some_and(|at| clock < at + WARM)
    }

    /// Makes a change at `clock`, noting where it shut what was up.
    fn change(&mut self, clock: f64, f: impl FnOnce(&mut Tips)) {
        let (was, shut) = (self.up(), self.shut);
        f(self);
        self.shut = if was && !self.up() { Some(clock) } else { shut };
    }

    /// Return pressed the control the keyboard is on.
    fn entered(&mut self, clock: f64) {
        if self.focus {
            self.change(clock, Tips::close);
        }
    }

    /// The pointer came onto `key` or left it. `due` holds the tooltip back until then.
    pub fn hover(&mut self, key: &str, on: bool, due: Option<f64>) {
        if on {
            if self.key != key {
                let key = key.into();
                *self = Tips {
                    key,
                    due,
                    came: std::mem::take(&mut self.came),
                    ..Tips::default()
                };
            } else if !self.is_open(key) {
                self.due = due;
            }
            self.over = true;
        } else if self.key == key {
            self.over = false;
            self.focus = false;
            self.left = self.spent;
            self.due = None;
        }
    }

    /// Notes that the pointer moved over `key`.
    fn note_move(&mut self, key: &str, clock: f64) {
        let last = &mut self.came;
        if clock >= last.at + TOGETHER {
            last.over.clear();
        }
        last.at = clock;
        if !last.over.iter().any(|k| k == key) {
            last.over.push(key.into());
        }
    }

    /// `key` came under a pointer that lay still, as a page opening or a list
    /// scrolling puts it there: it waits for a move.
    fn wait_for_move(&mut self, clock: f64) {
        let last = &self.came;
        let moved = clock < last.at + TOGETHER && last.over.contains(&self.key);
        if !moved && !self.focus {
            (self.spent, self.left, self.due) = (true, true, None);
        }
    }

    /// The pointer moved over `key`. Whether that lets its tooltip open again.
    pub fn moved(&mut self, key: &str, due: Option<f64>) -> bool {
        let again = self.key == key && self.left;
        if again {
            self.left = false;
            self.spent = false;
            self.due = due;
        }
        again
    }

    /// The pointer came onto `key`'s tooltip or left it.
    pub fn content(&mut self, key: &str, on: bool) {
        if self.key == key {
            self.inside = on;
        }
    }

    /// `key` gained focus or lost it. `visible` is whether the keyboard put it there.
    pub fn focus(&mut self, key: &str, on: bool, visible: bool) {
        if on && visible {
            *self = Tips {
                key: key.into(),
                over: self.over && self.key == key,
                focus: true,
                came: std::mem::take(&mut self.came),
                ..Tips::default()
            };
        } else if !on && self.key == key {
            self.focus = false;
            self.spent = self.over || self.left;
        }
    }

    /// Shuts whatever is up.
    pub fn close(&mut self) {
        self.spent = true;
        self.inside = false;
        self.due = None;
    }

    /// Shuts what is up for an Escape, which is then spent. Whether any was.
    pub fn escape(&mut self, clock: f64) -> bool {
        let up = self.up();
        if up {
            self.change(clock, Tips::close);
        }
        up
    }

    /// Opens a delayed one whose time has come. Whether it did.
    pub fn tick(&mut self, clock: f64) -> bool {
        let up = self.due.is_some_and(|due| clock >= due);
        if up {
            self.due = None;
        }
        up
    }
}

enum Piece {
    Words(String),
    Keys(Caps),
    El(El),
}

/// `tooltip.tsx`: what a control says when it is pointed at. Hang one on with
/// `app.tip(…)`. A name cut short by its row wants [`crate::truncated`] instead.
pub struct Tip {
    pieces: Vec<Piece>,
    lines: Vec<(String, bool)>,
    side: Side,
    align: Align,
    delay: f64,
    alone: bool,
    shown: bool,
}

impl Tip {
    /// One that reads `words`.
    pub fn new(words: impl Into<String>) -> Tip {
        Tip::empty().words(words)
    }

    /// One with nothing in it yet, for [`Tip::keys`] or [`Tip::line`] to fill.
    pub fn empty() -> Tip {
        Tip {
            pieces: Vec::new(),
            lines: Vec::new(),
            side: Side::Top,
            align: Align::Center,
            delay: 0.0,
            alone: false,
            shown: false,
        }
    }

    /// More words, after whatever is there.
    pub fn words(mut self, words: impl Into<String>) -> Self {
        self.pieces.push(Piece::Words(words.into()));
        self
    }

    /// Keycaps, after whatever is there. None at all where nothing is bound.
    pub fn keys(mut self, caps: Caps) -> Self {
        if !caps.is_empty() {
            self.pieces.push(Piece::Keys(caps));
        }
        self
    }

    /// Anything else, after whatever is there.
    pub fn child(mut self, e: El) -> Self {
        self.pieces.push(Piece::El(e));
        self
    }

    /// `flex-col`: a line of its own under the last, in place of the pieces.
    pub fn line(mut self, words: impl Into<String>) -> Self {
        self.lines.push((words.into(), false));
        self
    }

    /// A line in the medium weight, for the name a row cut short.
    pub fn title(mut self, words: impl Into<String>) -> Self {
        self.lines.push((words.into(), true));
        self
    }

    /// Which side of its control it opens on: above unless told.
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// Which edge it lines up with: its middle unless told.
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Seconds of hovering before it opens. None unless told; focus never waits,
    /// nor does one reached straight from another.
    pub fn delay(mut self, secs: f64) -> Self {
        self.delay = secs;
        self
    }

    /// `skipDelayDuration={0}`: it waits its delay out wherever the pointer came from.
    pub fn always_waits(mut self) -> Self {
        self.alone = true;
        self
    }

    /// Up whether or not it is pointed at, to say what went wrong.
    pub fn shown(mut self, shown: bool) -> Self {
        self.shown = shown;
        self
    }

    fn surface(self, look: &Look) -> El {
        let ink = look.var("--popover-foreground");
        let words = |words: String, style| text(words).font(style).color(ink).wrap().shrink();
        let keyed = self.pieces.iter().any(|p| matches!(p, Piece::Keys(_)));
        // React means only the capped side to be tighter, but its selector
        // skips bare words, so both are.
        let side = if keyed { 6.0 } else { 12.0 };
        let body = if self.lines.is_empty() {
            row()
                .gap(6.0)
                .items_center()
                .children(self.pieces.into_iter().filter_map(|p| match p {
                    Piece::Words(w) => Some(words(w, type_::XS)),
                    Piece::Keys(caps) => shortcut_keys(look, &caps),
                    Piece::El(e) => Some(e),
                }))
        } else {
            col()
                .gap(2.0)
                .items_start()
                .children(self.lines.into_iter().map(|(w, medium)| {
                    let style = if medium { type_::medium(type_::XS) } else { type_::XS };
                    words(w, style).wrap_anywhere()
                }))
        };
        let body = body
            .px(side)
            .py(6.0)
            .max_w(320.0)
            .radius(radius::MD)
            .border(1.0, look.c.border)
            .border_layout();
        shadows(popover_surface(look, body), SHADOW_XS)
    }

    /// Hangs it on `trigger`, whose own key is `key`, and floats it while it is
    /// up. `at` finds the [`Tips`] in the state.
    pub fn build<S: 'static>(
        self,
        look: &Look,
        tips: &Tips,
        layer: &mut Layer,
        key: &str,
        trigger: El,
        at: fn(&mut S) -> &mut Tips,
    ) -> El {
        let owned = || key.to_string();
        let (k, delay, alone) = (owned(), self.delay, self.alone);
        let opens = move |tips: &Tips, clock: f64| {
            let waits = delay > 0.0 && (alone || !tips.warm(clock));
            waits.then_some(clock + delay)
        };
        let hover = BoolHandler::new(move |s: &mut S, on: bool, tx: &mut Tx| {
            let clock = tx.clock();
            let due = opens(at(s), clock);
            at(s).change(clock, |tips| {
                tips.hover(&k, on, due);
                if on {
                    tips.wait_for_move(clock);
                }
            });
            if let (true, Some(due)) = (on, due) {
                tx.wake_at(due);
            }
        });
        let press = BoolHandler::new(move |s: &mut S, on: bool, tx: &mut Tx| {
            if on {
                at(s).change(tx.clock(), Tips::close);
            }
            at(s).held = on;
        });
        let (k, moving) = (owned(), owned());
        let mut trigger = trigger
            .on_pointer_move_local(move |s: &mut S, _, tx: &mut Tx| {
                if at(s).held && at(s).key == moving {
                    return tx.live_only();
                }
                at(s).note_move(&moving, tx.clock());
                let due = opens(at(s), tx.clock());
                match (at(s).moved(&moving, due), due) {
                    (true, Some(due)) => tx.wake_at(due),
                    (true, None) => {}
                    (false, _) => tx.live_only(),
                }
            })
            .chain_on_hover_change_handler(hover)
            .chain_on_pressing_change_handler(press)
            .chain_on_key_preview(move |s: &mut S, key: &KeyEvent, tx: &mut Tx| {
                if key.key == Key::Enter {
                    at(s).entered(tx.clock());
                }
                false
            })
            .chain_on_focus_change(move |s: &mut S, on: bool, tx: &mut Tx| {
                let visible = tx.focus_visible();
                at(s).change(tx.clock(), |tips| tips.focus(&k, on, visible));
            });
        if self.shown || tips.is_open(key) {
            let (side, align) = (self.side, self.align);
            let surface_key = format!("{key}/tip");
            trigger = trigger.described_by(surface_key.clone());
            let k = owned();
            // The gap belongs to the tooltip, so the pointer can cross it
            // without the tooltip shutting on the way.
            let hung = match side {
                Side::Top | Side::Bottom => col().py(GAP),
                _ => row().px(GAP),
            };
            let hung = hung
                .key(format!("{key}/tip-hung"))
                .child(self.surface(look).key(surface_key).role("tooltip"))
                .chain_on_hover_change_handler(BoolHandler::new(move |s: &mut S, on: bool, tx: &mut Tx| {
                    at(s).change(tx.clock(), |tips| tips.content(&k, on))
                }))
                .on_escape(move |s: &mut S, tx: &mut Tx| {
                    at(s).change(tx.clock(), Tips::close);
                })
                .transition(slide(side, align))
                .anchored(key, side, align, 0.0)
                .anchored_margin(0.0);
            layer.push(hung);
        }
        trigger
    }
}

/// In: a fade, 95% to whole about the edge it hangs by, and 8px out from the
/// control. Out: the fade and the scale alone.
fn slide(side: Side, align: Align) -> Transition {
    let along = match align {
        Align::Start => 0.0,
        Align::End => 1.0,
        _ => 0.5,
    };
    let (edge, from) = match side {
        Side::Top => (Vec2::new(along, 1.0), (0.0, 8.0)),
        Side::Bottom => (Vec2::new(along, 0.0), (0.0, -8.0)),
        Side::Left => (Vec2::new(1.0, along), (8.0, 0.0)),
        _ => (Vec2::new(0.0, along), (-8.0, 0.0)),
    };
    let zoom = Transition::scale_anchor(0.95, edge);
    Transition::asymmetric(zoom.combined(Transition::offset(from.0, from.1)), zoom).springs(ANIMATE)
}

/// `TruncatedText.tsx`: `words` cut after `lines`, shown whole in a tooltip
/// only while they are cut. The caller gives it a font and a colour.
pub fn truncated(words: &str, lines: usize) -> El {
    let e = text(words);
    let e = if lines > 1 {
        e.wrap_anywhere().max_lines(lines)
    } else {
        e.truncate()
    };
    e.help_when_truncated(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn over(key: &str) -> Tips {
        let mut tips = Tips::default();
        tips.hover(key, true, None);
        tips
    }

    #[test]
    fn opens_at_once_and_shuts_on_leaving() {
        let mut tips = over("a");
        assert!(tips.is_open("a") && !tips.is_open("b"));
        tips.hover("a", false, None);
        assert!(!tips.is_open("a"));
    }

    #[test]
    fn a_press_shuts_it_until_the_pointer_has_left() {
        let mut tips = over("a");
        tips.close();
        assert!(!tips.is_open("a"));
        assert!(!tips.moved("a", None), "it has not left");
        tips.hover("a", false, None);
        tips.focus("a", false, false);
        tips.hover("a", true, None);
        assert!(!tips.is_open("a"), "a menu shut over a still pointer");
        assert!(tips.moved("a", None) && tips.is_open("a"));
    }

    #[test]
    fn an_escape_is_spent_only_on_one_that_is_up() {
        let mut tips = over("a");
        assert!(tips.escape(0.0) && !tips.is_open("a"));
        assert!(!tips.escape(0.0), "nothing is left to shut");
        let mut waits = Tips::default();
        waits.hover("a", true, Some(1.0));
        assert!(!waits.escape(0.0));
        assert!(waits.tick(1.0) && waits.is_open("a"), "one still to open is left alone");
    }

    #[test]
    fn only_focus_the_keyboard_gave_opens_it() {
        let mut tips = Tips::default();
        tips.focus("a", true, false);
        assert!(!tips.is_open("a"));
        tips.focus("a", true, true);
        assert!(tips.is_open("a"));
        tips.focus("a", false, false);
        assert!(!tips.is_open("a"));
    }

    #[test]
    fn the_newest_wins_and_an_old_leave_changes_nothing() {
        let mut tips = over("a");
        tips.focus("b", true, true);
        assert!(tips.is_open("b") && !tips.is_open("a"));
        tips.hover("a", false, None);
        assert!(tips.is_open("b"));
    }

    #[test]
    fn the_next_one_opens_at_once_for_a_while_after() {
        let mut tips = over("a");
        assert!(tips.warm(9.0));
        tips.change(9.0, |t| t.hover("a", false, None));
        assert!(tips.warm(9.2) && !tips.warm(9.4));
        tips.hover("b", true, Some(9.9));
        tips.change(9.5, |t| t.hover("b", false, None));
        assert!(!tips.warm(9.5), "one that never opened warms nothing");
    }

    #[test]
    fn return_shuts_the_one_the_keyboard_is_on() {
        let mut tips = over("a");
        tips.entered(0.0);
        assert!(tips.is_open("a"), "it pressed something else");
        tips.focus("a", true, true);
        tips.entered(0.0);
        assert!(!tips.is_open("a"));
    }

    #[test]
    fn it_stays_while_the_pointer_is_on_it() {
        let mut tips = over("a");
        tips.hover("a", false, None);
        tips.content("a", true);
        assert!(tips.is_open("a"));
        tips.content("a", false);
        assert!(!tips.is_open("a"));
    }

    #[test]
    fn a_control_that_comes_under_a_still_pointer_waits_for_a_move() {
        let mut tips = Tips::default();
        tips.note_move("row", 1.0);
        tips.note_move("a", 1.0);
        tips.hover("row", true, None);
        tips.wait_for_move(1.0);
        tips.hover("a", true, None);
        tips.wait_for_move(1.0);
        assert!(tips.is_open("a"), "the pointer moved onto it");
        tips.close();
        tips.hover("b", true, None);
        tips.wait_for_move(1.01);
        assert!(!tips.is_open("b"), "a page opened under the pointer");
        assert!(tips.moved("b", None));
        assert!(tips.is_open("b"));
    }

    #[test]
    fn a_delayed_one_waits_and_a_short_visit_never_opens_it() {
        let mut tips = Tips::default();
        tips.hover("a", true, Some(1.5));
        assert!(!tips.is_open("a") && !tips.tick(1.4));
        assert!(tips.tick(1.5) && tips.is_open("a"));
        tips.hover("a", false, None);
        tips.hover("a", true, Some(3.0));
        tips.hover("a", false, None);
        assert!(!tips.tick(3.0) && !tips.is_open("a"));
    }
}
