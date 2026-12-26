//! The break screen (`BreakOverlay.tsx`): the whole window, a one-minute
//! countdown, and one way out.

use std::cell::Cell;
use std::rc::Rc;

use rune::{
    Anim, Blend, Color, Cursor, Curve, Easing, El, Key, KeyFallback, Live, LiveRev, Spring, SpringPair, TextStyle,
    Transition, Velocity, canvas_with_live, col, el, row, text,
};
use ui_base::kit::headless::Dialog;
use ui_base::kit::shadows;
use ui_base::theme::Theme;
use ui_base::{App, Shortcut, fade, pressed, radius, type_};
use ui_breaks::{BreakSettings, CARDS, Card, Reel, face, ink, title};

use crate::State;

/// The way out is held shut this long, so a break can't be dismissed on reflex
/// before it has been read.
const LOCK: f64 = 10.0;
const BREAK: f64 = 60.0;
/// A bar's `transition-colors duration-500`.
const BAR_FADE: f64 = 0.5;
const BAR_EASE: Easing = Easing::cubic(0.4, 0.0, 0.2, 1.0);

/// Chords that act on the app as a whole, and still do under the break screen.
const APP_WIDE: [Shortcut; 7] = [
    Shortcut::Settings,
    Shortcut::ThemeNext,
    Shortcut::ModeToggle,
    Shortcut::PanelSide,
    Shortcut::ZoomIn,
    Shortcut::ZoomOut,
    Shortcut::ZoomReset,
];

/// One break, from the moment it opened.
pub(crate) struct Screen {
    card: &'static Card,
    reel: Reel,
    /// By the window's clock in seconds, and by the wall's in ms.
    opened: (f64, i64),
    /// Seconds in, for the bars, which are drawn without the view.
    since: Rc<Cell<f64>>,
    bars: LiveRev,
    /// Whole seconds left of the minute, and whether the way out is open.
    left: u32,
    pub free: bool,
    tilt: Tilt,
}

impl Screen {
    /// Opens on a card picked at random from those left on in Settings, or from
    /// all of them if a stale setting leaves none.
    pub fn open(settings: &BreakSettings, clock: f64, now: i64, roll: u64) -> Screen {
        let mut on: Vec<_> = CARDS.iter().filter(|c| settings.has(c.name)).collect();
        if on.is_empty() {
            on = CARDS.iter().collect();
        }
        let card = on[(roll % on.len() as u64) as usize];
        Screen {
            card,
            reel: Reel::new(card.scene),
            opened: (clock, now),
            since: Rc::default(),
            bars: LiveRev::default(),
            left: seconds_left(BREAK, 0.0),
            free: false,
            tilt: Tilt::default(),
        }
    }

    /// Moves it on to `clock`, `now` being the wall's. Whether the view must be
    /// drawn again, and in how many seconds the next frame is wanted.
    pub fn step(&mut self, clock: f64, now: i64, still: bool) -> (bool, Option<f64>) {
        // The window's clock stops while the machine sleeps, and a break slept through is over.
        let since = (clock - self.opened.0).max((now - self.opened.1) as f64 / 1000.0);
        let moving = self.reel.step(clock, still);
        let (left, free) = (seconds_left(BREAK, since), since >= LOCK);
        let redraw = (left, free) != (self.left, self.free);
        (self.left, self.free) = (left, free);
        let counting = since < BREAK + BAR_FADE;
        if counting || self.since.get() < BREAK + BAR_FADE {
            self.since.set(since);
            self.bars.bump();
        }
        let next = if moving { Some(0.0) } else { next_change(since) };
        (redraw, next)
    }
}

/// Seconds until the countdown next looks different: none left once its last bar is out.
fn next_change(since: f64) -> Option<f64> {
    let into = since.max(0.0).fract();
    let fading = since >= 1.0 && into < BAR_FADE;
    (since < BREAK + BAR_FADE).then_some(if fading { 0.0 } else { 1.0 - into })
}

/// Whole seconds left of `span`, ticking once a second.
fn seconds_left(span: f64, since: f64) -> u32 {
    // The clock's own rounding must not hold a second back.
    (span - since - 1e-6).ceil().max(0.0) as u32
}

/// How lit bar `i` is, from 1 to 0: it goes out as the count passes it.
fn lit(i: u32, since: f64) -> f32 {
    let out = (since - (BREAK - f64::from(i))) / BAR_FADE;
    1.0 - BAR_EASE.eval(out.clamp(0.0, 1.0) as f32)
}

/// Floats the break screen over the window.
pub(crate) fn draw(screen: &Screen, app: &App) {
    let look = app.look();
    // `animate-in fade-in-0`: 150ms.
    let fades = Transition::opacity().springs(SpringPair::new(Spring::new(0.15, 0.0), Spring::new(0.15, 0.0)));
    let content = col()
        .w_full()
        .h_full()
        .center()
        .gap(40.0)
        .padding(32.0)
        // The screen itself, not "I'm back": a key pressed mid-thought as it
        // landed would otherwise end the break unseen.
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .key_layer(|app: &mut App, key, tx| {
            let chord = key.mods.cmd || key.mods.ctrl || key.mods.alt || key.mods.logo;
            let its_own = !chord
                && match &key.key {
                    Key::Escape | Key::Tab | Key::Enter => true,
                    Key::Text(typed) => typed == " ",
                    _ => false,
                };
            // The system's own keys. Not every `Close`: ⌘W would shut the window mid-break.
            let system = match tx.key_fallback() {
                Some(KeyFallback::Minimize | KeyFallback::WindowMenu) => true,
                Some(KeyFallback::Close) => key.mods.alt,
                _ => false,
            };
            !its_own && !system && !APP_WIDE.iter().any(|s| pressed(app, *s, key, tx))
        })
        .transition(fades)
        .children([big_card(screen, look), countdown(screen, look), back(screen.free, look)]);
    app.float(|layer| {
        Dialog::new("break")
            .open(true)
            .label(screen.card.text)
            .click_outside(false)
            .scrim(el().fill(fade(look.c.popover, 0.95)).transition(fades))
            .content(content)
            // Escape is the same way out as the button, so it waits out the same lock.
            .on_close_tx(|app: &mut App, _| {
                if app
                    .part::<State>()
                    .and_then(|s| s.screen.as_ref())
                    .is_some_and(|s| s.free)
                {
                    crate::done(app);
                }
            })
            .build(layer);
    });
}

/// The reminder as a card: striped, a drawing on top and the line under it.
fn big_card(screen: &Screen, look: &Theme) -> El {
    let ink = ink(look);
    let black = |y, blur, spread, alpha: u8| rune::Shadow {
        x: 0.0,
        y,
        blur,
        spread,
        color: Color::BLACK.alpha(f32::from(alpha) / 255.0),
        inset: false,
    };
    let drawing = screen.reel.draw(ink).size(128.0 * 160.0 / 110.0, 128.0);
    let style = TextStyle::new(22.0, 400.0)
        .lh(type_::line(22.0 * 1.15))
        .tracking(22.0 * -0.03);
    let card = face(look, radius::XL)
        .key("card")
        .w(288.0)
        .child(row().h(144.0).pt(16.0).items_end().justify_center().child(drawing))
        .child(
            el().px(20.0)
                .pt(16.0)
                .pb(20.0)
                .child(title(screen.card.text, style, 248.0, ink)),
        );
    let card = shadows(card, [black(0.0, 0.0, 1.0, 0x0F), black(10.0, 24.0, -12.0, 0x40)]);
    el().key("tilt")
        .on_pointer_move_local(|app: &mut App, at, tx| {
            let still = app.window.get().reduced_motion;
            if let Some(screen) = app.part_mut::<State>().screen.as_mut().filter(|_| !still) {
                screen.tilt.follow(at.x / at.w, at.y / at.h);
            }
            tx.live_only();
        })
        .on_hover_change(|app: &mut App, on, _| {
            if let Some(screen) = app.part_mut::<State>().screen.as_mut() {
                screen.tilt.following = on;
                if !on {
                    screen.tilt.set(REST);
                }
            }
        })
        .child(screen.tilt.turn(card))
}

fn countdown(screen: &Screen, look: &Theme) -> El {
    let (on, since) = (look.c.foreground, screen.since.clone());
    let bars = canvas_with_live(&screen.bars, move |[_, h], _, shape| {
        (0..60).fold(shape, |shape, i| {
            let alpha = 0.1 + 0.7 * lit(i, since.get());
            shape.rounded_rect([i as f32 * 6.0, 0.0, 2.0, h], 1.0, fade(on, alpha))
        })
    });
    let time = TextStyle {
        features: "'tnum' 1",
        ..type_::XS.mono()
    };
    let left = format!("{}:{:02}", screen.left / 60, screen.left % 60);
    col()
        .key("countdown")
        .a11y_hidden()
        .items_center()
        .gap(12.0)
        .child(bars.size(60.0 * 2.0 + 59.0 * 4.0, 48.0))
        .child(text(left).font(time).color(look.c.muted_foreground))
}

/// The way out.
fn back(free: bool, look: &Theme) -> El {
    let c = &look.c;
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
    let mut label = text("I'm back").font(style).color(c.muted_foreground);
    let mut line = el()
        .pin(Some(0.0), None, Some(0.0), Some(UNDERLINE))
        .h(1.0)
        .fill(c.muted_foreground);
    if free {
        label = label.group_color(c.foreground);
        line = line.group_fill(c.foreground);
    }
    let button = row()
        .key("break/back")
        .role("button")
        .label("I'm back")
        .radius(radius::SM)
        .hover_group_pointer()
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT)
        .focus_ring(2.0, 0.0, c.ring)
        .child(label)
        .child(line)
        .focusable(true)
        .press_on_return()
        .on_press(crate::done);
    if free {
        button
    } else {
        button.disabled(true).cursor(Cursor::NotAllowed).dim(0.4)
    }
}

/// Up from the line box's foot to a rule 4px under the baseline
/// (`underline-offset-4`).
const UNDERLINE: f32 = 0.0;

/// The card's lean, written straight to the window: a redraw per pointer move
/// would build the whole view at the mouse's rate for a picture.
struct Tilt {
    /// About x, y and z, in radians, in the order Rune turns them.
    lean: [Live<f32>; 3],
    following: bool,
}

/// How the card lies when nothing is over it, in degrees as CSS writes it:
/// `rotateX(6deg) rotateY(-8deg) rotateZ(1deg)`.
const REST: [f32; 3] = [6.0, -8.0, 1.0];

impl Default for Tilt {
    fn default() -> Self {
        Tilt {
            lean: angles(REST).map(Live::new),
            following: false,
        }
    }
}

impl Tilt {
    /// Leans toward the pointer, `x` and `y` being where it is across the card, 0 to 1.
    fn follow(&self, x: f32, y: f32) {
        self.set([(0.5 - y) * 12.0, (x - 0.5) * 12.0, 0.0]);
    }

    fn set(&self, css: [f32; 3]) {
        for (live, to) in self.lean.iter().zip(angles(css)) {
            live.set(to);
        }
    }

    fn turn(&self, card: El) -> El {
        let curve = if self.following {
            Curve::tween(0.08, Easing::EASE_OUT)
        } else {
            Curve::tween(0.6, Easing::cubic(0.2, 0.8, 0.2, 1.0))
        };
        // A CSS transition: each new target starts again from where the card is.
        let anim = Anim {
            blend: Blend::Merge,
            velocity: Velocity::Zero,
            ..curve.into()
        };
        let [x, y, z] = self.lean.each_ref().map(|live| live.smooth_with(anim));
        card.perspective(900.0)
            .live_rotate_x(x)
            .live_rotate_y(y)
            .live_rotation(z)
    }
}

/// Turns CSS's `rotateX(a) rotateY(b) rotateZ(c)`, in degrees, into the angles
/// that lie the same way in Rune, which turns about z, then y, then x.
fn angles(css: [f32; 3]) -> [f32; 3] {
    let [(sa, ca), (sb, cb), (sc, cc)] = css.map(|deg| deg.to_radians().sin_cos());
    let (r00, r10) = (cb * cc, ca * sc + sa * sb * cc);
    let (r20, r21, r22) = (sa * sc - ca * sb * cc, sa * cc + ca * sb * sc, ca * cb);
    [r21.atan2(r22), -r20.asin(), r10.atan2(r00)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_minute_ticks_down_once_a_second_and_stops_at_nothing() {
        let left = |since| seconds_left(BREAK, since);
        assert_eq!(
            [0.0, 0.4, 1.0, 1.5, 59.5, 60.0, 90.0].map(left),
            [60, 60, 59, 59, 1, 0, 0]
        );
    }

    #[test]
    fn a_bar_goes_out_over_half_a_second_from_the_last() {
        assert_eq!((lit(59, 0.9), lit(59, 1.5), lit(58, 1.5)), (1.0, 0.0, 1.0));
        assert!((0.0..1.0).contains(&lit(59, 1.2)));
        assert_eq!(lit(0, 60.5), 0.0);
    }

    #[test]
    fn a_break_slept_through_is_over() {
        let mut screen = Screen::open(&BreakSettings::default(), 0.0, 0, 0);
        screen.step(3.0, 3_000, false);
        assert_eq!((screen.left, screen.free), (57, false));
        screen.step(3.1, 3_600_000, false);
        assert_eq!((screen.left, screen.free), (0, true));
    }

    #[test]
    fn a_still_screen_is_drawn_only_while_a_bar_goes_out() {
        assert_eq!(
            [0.0, 0.25, 1.0, 1.25, 1.5].map(next_change),
            [1.0, 0.75, 0.0, 0.0, 0.5].map(Some)
        );
        assert_eq!([60.25, 60.5].map(next_change), [Some(0.0), None]);
    }

    #[test]
    fn a_break_opens_only_on_a_card_left_on() {
        let mut settings = BreakSettings::default();
        let picks = |s: &BreakSettings| -> Vec<_> { (0..12).map(|n| Screen::open(s, 0.0, 0, n).card.name).collect() };
        assert!(picks(&settings).iter().all(|name| settings.has(name)));
        settings.off = CARDS.iter().map(|c| c.name.into()).collect();
        let any = picks(&settings);
        assert!(CARDS.iter().all(|c| any.contains(&c.name)));
    }

    /// Both orders put the card's corners in the same place.
    #[test]
    fn the_angles_lie_as_the_css_does() {
        type M = [[f32; 3]; 3];
        let times = |a: M, b: M| -> M {
            std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
        };
        let x = |a: f32| [[1.0, 0.0, 0.0], [0.0, a.cos(), -a.sin()], [0.0, a.sin(), a.cos()]];
        let y = |a: f32| [[a.cos(), 0.0, a.sin()], [0.0, 1.0, 0.0], [-a.sin(), 0.0, a.cos()]];
        let z = |a: f32| [[a.cos(), -a.sin(), 0.0], [a.sin(), a.cos(), 0.0], [0.0, 0.0, 1.0]];
        let [a, b, c] = REST.map(f32::to_radians);
        let [ax, ay, az] = angles(REST);
        let (css, ours) = (times(times(x(a), y(b)), z(c)), times(times(z(az), y(ay)), x(ax)));
        for (p, q) in css.as_flattened().iter().zip(ours.as_flattened()) {
            assert!((p - q).abs() < 1e-5, "{css:?} {ours:?}");
        }
    }
}
