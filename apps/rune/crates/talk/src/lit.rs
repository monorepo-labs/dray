//! The border a jumped-to message wears for a moment.

use std::time::Duration;

use rune::{Curve, Easing, El, Transition, Tx, el};
use ui_base::App;
use ui_base::theme::fade;

use crate::Talk;

/// How long it keeps its border before it fades, and how long the fade takes.
const LIT: Duration = Duration::from_millis(1000);
const FADE: Duration = Duration::from_millis(500);

/// The message with a border, and whether that is on its way out.
#[derive(Default)]
pub(crate) struct Lit {
    of: Option<(String, bool)>,
    turn: u64,
}

/// Borders the message `event` for a moment. [`lit`] draws it.
pub fn light(app: &mut App, event: &str) {
    let lit = &mut app.part_mut::<Talk>().lit;
    lit.of = Some((event.into(), false));
    lit.turn += 1;
    let turn = lit.turn;
    app.after(LIT, move |app, _: &mut Tx| {
        let lit = &mut app.part_mut::<Talk>().lit;
        if let Some((_, fading)) = lit.of.as_mut().filter(|_| lit.turn == turn) {
            *fading = true;
        }
    });
    app.after(LIT + FADE, move |app, _| {
        let lit = &mut app.part_mut::<Talk>().lit;
        if lit.turn == turn {
            lit.of = None;
        }
    });
}

/// `e`, the bubble of the message `event`, bordered while it is lit.
pub fn lit(app: &App, event: &str, corner: f32, e: El) -> El {
    const WIDTH: f32 = 1.5;
    let of = app.part::<Talk>().and_then(|t| t.lit.of.as_ref());
    let Some((_, fading)) = of.filter(|(id, _)| id == event) else {
        return e;
    };
    let out = Some(-WIDTH);
    e.child(
        el().key("lit")
            .pin(out, out, out, out)
            .radius(corner + WIDTH)
            .border(WIDTH, fade(app.look().c.foreground, 0.32))
            .a11y_hidden()
            .inert()
            .animated_changes()
            .transition(Transition::none())
            .opacity(if *fading { 0.0 } else { 1.0 })
            .opacity_motion(Curve::tween(FADE.as_secs_f32(), Easing::cubic(0.0, 0.0, 0.58, 1.0))),
    )
}
