//! The shape of a chat its server has not answered for yet
//! (`TranscriptSkeleton.tsx`).

use rune::{El, col, el, row};
use ui_base::kit::{Look, shadows};
use ui_base::theme::{fade, motion};
use ui_base::{App, radius, shell::COLUMN};

use crate::said;

/// A prompt's width, a tool row's, and an answer's lines.
type Turn = (f32, f32, &'static [f32]);

const TURNS: [Turn; 2] = [
    (2.0 / 5.0, 112.0, &[1.0, 11.0 / 12.0, 3.0 / 5.0]),
    (1.0 / 4.0, 160.0, &[1.0, 1.0, 5.0 / 6.0, 2.0 / 5.0]),
];

/// Two made-up turns, at the foot as a chat opens, breathing as one. `still`
/// where nothing is trying to reach the server: that would promise an answer.
/// `session`'s prompts waiting on its machine to wake stand under them.
pub fn skeleton(app: &App, session: &str, still: bool) -> El {
    let turns = turns(app.look(), still);
    let turns = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .justify_center()
        .clip_y()
        .child(turns);
    let held = said::held(app, session);
    let held = (!held.is_empty()).then(|| {
        // No Esc hint: a cancel goes to the machine, which is what is down.
        let rows = said::waiting(app, session, &held, false);
        let rows = col().w_full().max_w(COLUMN).px(24.0).pb(24.0).child(rows);
        row().w_full().justify_center().child(rows)
    });
    crate::measured(col().w_full().h_full(), session)
        .child(turns)
        .children(held)
}

fn turns(look: &Look, still: bool) -> El {
    let ink = |alpha| fade(look.c.muted_foreground, alpha);
    let bar = |alpha| el().h(10.0).radius(5.0).fill(ink(alpha));
    let turn = |(prompt, tool, answer): Turn| {
        let bubble = el()
            .self_end()
            .w_frac(prompt)
            .h(40.0)
            .radius(radius::XL)
            .fill(look.c.card);
        let tool = row()
            .gap(8.0)
            .items_center()
            .child(el().size(14.0, 14.0).radius(7.0).fill(ink(0.15)))
            .child(bar(0.15).w(tool));
        let answer = col().gap(14.0).children(answer.iter().map(|w| bar(0.1).w_frac(*w)));
        col()
            .w_full()
            .gap(20.0)
            .child(shadows(bubble, look.shadow("--shadow-card")))
            .child(tool)
            .child(answer)
    };
    let turns = col()
        .key("skeleton")
        .w_full()
        .h_full()
        .max_w(COLUMN)
        .justify_end()
        .gap(40.0)
        .padding(24.0)
        .mask_fade_y(0.45, 0.0)
        .a11y_hidden()
        .children(TURNS.map(turn));
    if still { turns } else { motion::pulse(turns) }
}
