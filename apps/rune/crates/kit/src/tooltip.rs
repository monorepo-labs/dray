use rune::{Align, BoolHandler, El, Side, Transition, Tx, Vec2, col, row, text};
use ui_theme::{radius, type_};

use crate::keys::shortcut_keys;
use crate::{ANIMATE, Caps, Layer, Look, SHADOW_XS, popover_surface, shadows};

/// The gap between a tooltip and what it names.
const GAP: f32 = 6.0;

/// Which tooltip is up. The app holds one, so there is only ever one.
///
/// Radix's rules: it opens on hover or on focus the keyboard gave, closes on
/// leaving, blur, a press or Escape, and once closed under the pointer stays
/// closed until the pointer has left.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tips {
    key: String,
    over: bool,
    /// The pointer is on the tooltip itself, or crossing to it.
    inside: bool,
    focus: bool,
    spent: bool,
    /// When a delayed one opens, on [`Tx::clock`].
    due: Option<f64>,
}

impl Tips {
    /// Whether `key`'s tooltip is up.
    pub fn is_open(&self, key: &str) -> bool {
        self.key == key && !self.spent && self.due.is_none() && (self.over || self.inside || self.focus)
    }

    /// The pointer came onto `key` or left it. `due` holds the tooltip back until then.
    pub fn hover(&mut self, key: &str, on: bool, due: Option<f64>) {
        if on {
            if self.key != key {
                let key = key.into();
                *self = Tips {
                    key,
                    due,
                    ..Tips::default()
                };
            } else if !self.is_open(key) {
                self.due = due;
            }
            self.over = true;
        } else if self.key == key {
            self.over = false;
            self.focus = false;
            self.spent = false;
            self.due = None;
        }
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
                ..Tips::default()
            };
        } else if !on && self.key == key {
            self.focus = false;
            self.spent = self.over;
        }
    }

    /// Shuts whatever is up. Whether anything was.
    pub fn close(&mut self) -> bool {
        let was = self.is_open(&self.key);
        self.spent = true;
        self.inside = false;
        self.due = None;
        was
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
    delay: f64,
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
            delay: 0.0,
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

    /// Seconds of hovering before it opens. None unless told; focus never waits.
    pub fn delay(mut self, secs: f64) -> Self {
        self.delay = secs;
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
        let (k, delay) = (owned(), self.delay);
        let hover = BoolHandler::new(move |s: &mut S, on: bool, tx: &mut Tx| {
            let due = (delay > 0.0).then(|| tx.clock() + delay);
            at(s).hover(&k, on, due);
            if let (true, Some(due)) = (on, due) {
                tx.wake_at(due);
            }
        });
        let press = BoolHandler::new(move |s: &mut S, on: bool, _: &mut Tx| {
            if on {
                at(s).close();
            }
        });
        let k = owned();
        let mut trigger = trigger
            .chain_on_hover_change_handler(hover)
            .chain_on_pressing_change_handler(press)
            .chain_on_focus_change(move |s: &mut S, on: bool, tx: &mut Tx| {
                let visible = tx.focus_visible();
                at(s).focus(&k, on, visible);
            });
        if tips.is_open(key) {
            let side = self.side;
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
                .chain_on_hover_change_handler(BoolHandler::new(move |s: &mut S, on: bool, _: &mut Tx| {
                    at(s).content(&k, on)
                }))
                .on_escape(move |s: &mut S, _: &mut Tx| {
                    at(s).close();
                })
                .transition(slide(side))
                .anchored(key, side, Align::Center, 0.0)
                .anchored_margin(0.0);
            layer.push(hung);
        }
        trigger
    }
}

/// In: a fade, 95% to whole about the edge it hangs by, and 8px out from the
/// control. Out: the fade and the scale alone.
fn slide(side: Side) -> Transition {
    let (edge, from) = match side {
        Side::Top => (Vec2::new(0.5, 1.0), (0.0, 8.0)),
        Side::Bottom => (Vec2::new(0.5, 0.0), (0.0, -8.0)),
        Side::Left => (Vec2::new(1.0, 0.5), (8.0, 0.0)),
        _ => (Vec2::new(0.0, 0.5), (-8.0, 0.0)),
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
        assert!(tips.close());
        assert!(!tips.is_open("a"));
        tips.hover("a", false, None);
        tips.hover("a", true, None);
        assert!(tips.is_open("a"));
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
    fn it_stays_while_the_pointer_is_on_it() {
        let mut tips = over("a");
        tips.hover("a", false, None);
        tips.content("a", true);
        assert!(tips.is_open("a"));
        tips.content("a", false);
        assert!(!tips.is_open("a"));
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
