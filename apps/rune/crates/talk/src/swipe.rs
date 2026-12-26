//! Two fingers swept right over a message reply to it (`useSwipeReply`).

use std::rc::Rc;
use std::time::Duration;

use rune::{Anim, Curve, Easing, El, Transition, Tx, WheelEvent, WheelForward, icon, row};
use ui_base::App;
use ui_base::icons::lucide;

use crate::Talk;
use crate::gesture::{FIRE_OFFSET, GESTURE_GAP_MS, Step, Tracker, swipe_offset};

/// The way back, a little past its rest.
const SPRING: Curve = Curve::tween(0.32, Easing::cubic(0.34, 1.4, 0.64, 1.0));
const FADE: Curve = Curve::tween(0.2, Easing::EASE);

/// Half the icon, which stays this far in from a message's ends.
const HALF: f32 = 14.0;

#[derive(Default)]
pub(crate) struct Swiping {
    tracker: Tracker<String>,
    /// The message last swiped, kept so it can spring back.
    of: String,
    /// Where on it the fingers are.
    y: f32,
    /// How far it has slid, and whether it is on its way back.
    x: f32,
    back: bool,
    wheels: u64,
}

impl Swiping {
    /// Whether `steps` move anything, and whether they reply.
    fn take(&mut self, steps: Vec<Step<String>>, y: f32) -> (bool, bool) {
        let (moved, mut fires) = (!steps.is_empty(), false);
        for step in steps {
            match step {
                Step::Move(id, travel) => {
                    if self.of != id || self.back {
                        self.y = y;
                    }
                    (self.of, self.x, self.back) = (id, swipe_offset(travel), false);
                }
                Step::Fire(_) => fires = true,
                Step::Settle(_) => (self.x, self.back) = (0.0, true),
            }
        }
        (moved, fires)
    }
}

fn wheel(app: &mut App, id: &str, scroller: &str, e: WheelEvent, tx: &mut Tx) -> (bool, bool) {
    // A pinch comes as a wheel with ctrl held.
    if e.mods.ctrl {
        return (false, false);
    }
    let swiping = &mut app.part_mut::<Talk>().swipe;
    let own = || Some(id.to_string());
    let steps = swiping.tracker.wheel(tx.clock() * 1000.0, e.dx, e.dy, own);
    let (moved, fires) = swiping.take(steps, e.y);
    if swiping.tracker.refused() {
        return (moved, false);
    }
    // We only listen: the chat goes on scrolling under a swipe, and after one.
    tx.forward_wheel_with(scroller, WheelForward::new().keep_handler(true));
    if !moved {
        tx.live_only();
    }
    if swiping.tracker.slides() {
        swiping.wheels += 1;
        let wheels = swiping.wheels;
        let gap = Duration::from_millis(GESTURE_GAP_MS as u64);
        app.after(gap, move |app, _| {
            let swiping = &mut app.part_mut::<Talk>().swipe;
            if swiping.wheels == wheels {
                let end = swiping.tracker.end();
                swiping.take(end.into_iter().collect(), 0.0);
            }
        });
    }
    (true, fires)
}

/// What a swipe runs once it has gone far enough.
pub type OnSwipe = Rc<dyn Fn(&mut App, &mut Tx)>;

/// `e`, the message `id`, sliding off a reply icon held at its rest edge while
/// it is swiped. Past a distance `reply` runs and it springs back. `scroller`
/// is the key of the chat it scrolls in.
pub fn swipe_reply(app: &App, id: &str, scroller: &str, e: El, reply: OnSwipe) -> El {
    let (of, scroller) = (id.to_string(), scroller.to_string());
    let e = e.on_wheel(move |app: &mut App, ev: WheelEvent, tx: &mut Tx| {
        let (ours, fires) = wheel(app, &of, &scroller, ev, tx);
        if fires {
            reply(app, tx);
        }
        ours
    });
    let Some(s) = app.part::<Talk>().map(|t| &t.swipe).filter(|s| s.of == id) else {
        return e;
    };
    let look = app.look();
    let (slide, fades): (Anim, Anim) = if s.back {
        (SPRING.into(), FADE.into())
    } else {
        (Anim::INSTANT, Anim::INSTANT)
    };
    let shown = ((s.x - 16.0) / (FIRE_OFFSET - 16.0)).clamp(0.0, 1.0);
    let tall = rune::memo::layout_with(id, |r| r[3]).unwrap_or(2.0 * HALF);
    let glyph = row()
        .key("swipe")
        .animated_changes()
        .transition(Transition::none())
        .absolute(0.0, s.y.clamp(HALF, (tall - HALF).max(HALF)) - HALF)
        .size(2.0 * HALF, 2.0 * HALF)
        .center()
        .radius(HALF)
        .fill(look.c.muted)
        .paint_order(1)
        .inert()
        .a11y_hidden()
        // Held at the rest edge while the message moves off it.
        .offset(-s.x, 0.0)
        .offset_motion(slide)
        .scale(0.6 + 0.4 * shown)
        .scale_motion(slide)
        .layer_opacity(shown)
        .opacity_motion(fades)
        .child(icon(&lucide::REPLY, 16.0).color(look.c.muted_foreground));
    let e = e.offset(s.x, 0.0).offset_motion(slide).child(glyph);
    if s.back { ui_base::kit::moves(e) } else { e }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Runtime, ScrollSpec, col, el};

    use super::*;

    fn view(app: &App, _: &mut Cx<App>) -> El {
        let message = el().key("message").w_full().h(100.0);
        let message = swipe_reply(app, "m", "chat", message, Rc::new(|_, _| {}));
        let rest = el().w_full().h(2000.0);
        col().size(400.0, 300.0).child(
            col()
                .key("chat")
                .size(400.0, 300.0)
                .scroll(ScrollSpec::default())
                .child(message)
                .child(rest),
        )
    }

    /// `wheels` a frame apart over the message, and where its top is after.
    fn swept(wheels: &[(f32, f32)]) -> f32 {
        let mut rt = Runtime::new(App::bare(), view, (400.0, 300.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        for (dx, dy) in wheels {
            rt.wheel_xy(200.0, 20.0, *dx, *dy);
            rt.frame(1.0 / 60.0);
        }
        rt.presented("message").expect("it is drawn").0[1]
    }

    #[test]
    fn the_chat_scrolls_on_after_a_swipe_that_fired_or_turned_down() {
        let down = [(0.0, -10.0); 5];
        let after = |swipe: usize| swept(&[&vec![(10.0, 0.0); swipe][..], &down].concat());
        let alone = after(0);
        assert!(alone <= -40.0, "{alone}");
        assert_eq!(after(12), alone, "fired");
        assert_eq!(after(3), alone, "turned down partway");
    }
}
