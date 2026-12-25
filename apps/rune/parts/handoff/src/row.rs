//! The row of canned prompts parked behind the composer
//! (`components/composer/HandoffRow.tsx`).
//!
//! It hides because most turns touch a file, so a row drawn on "there are
//! changes" would always be there. Four pixels of each button show.

use std::collections::HashSet;

use rune::{Anim, Blend, Curve, Easing, El, Icon, Tx, el, icon, row};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant};
use ui_base::{Action, App, Report};

use crate::actions::{Builtin, Offer};
use crate::status;

/// All that shows of the row while it is shut, and all the room it takes.
const RESERVE: f32 = 4.0;
/// The open row: a button and the reserve, so it clears the card's edge.
const OPEN: f32 = 32.0;
/// The card's own inner padding.
const INSET: f32 = 12.0;
/// `max-w-48`, less the padding, the glyph and the gap.
const LABEL: f32 = 192.0 - 22.0 - 14.0 - 4.0;

/// The same delay both ways: a pointer passing through opens nothing, and one
/// that overshoots on the way out comes back to a row still open.
const SLIDE: Anim = Anim {
    delay: 0.15,
    // A row turned back part way takes the shorter time CSS gives it.
    blend: Blend::Proportional,
    ..Anim::new(Curve::tween(0.2, Easing::cubic(0.0, 0.0, 0.2, 1.0)))
};

/// The sessions whose row is under the pointer, and those with focus in it.
#[derive(Default)]
struct Held {
    over: HashSet<String>,
    within: HashSet<String>,
}

fn is_open(app: &App, session: &str) -> bool {
    app.part::<Held>()
        .is_some_and(|h| h.over.contains(session) || h.within.contains(session))
}

fn mark(held: &mut HashSet<String>, session: &str, on: bool) {
    if on {
        held.insert(session.into());
    } else {
        held.remove(session);
    }
}

pub const fn glyph(builtin: Option<Builtin>) -> &'static Icon {
    match builtin {
        Some(Builtin::Commit) => &lucide::GIT_COMMIT_HORIZONTAL,
        // The sidebar row's and the panel toggle's own.
        Some(Builtin::Pr) => &lucide::GIT_PULL_REQUEST,
        Some(Builtin::RunServer) => &lucide::PLAY,
        None => &lucide::MESSAGE_SQUARE_TEXT,
    }
}

/// One button, for the row and for Settings' picture of it.
pub fn button(look: &Look, key: String, builtin: Option<Builtin>, label: String) -> Button {
    // `strokeWidth={1.5}`.
    let mark = icon(glyph(builtin), 14.0)
        .color(look.var("--secondary-foreground"))
        .icon_stroke_scale(0.75);
    Button::new(key)
        .leading(mark)
        .label(label)
        .label_max(LABEL)
        .size(Size::Sm)
        // An opaque fill: the transcript would read through an outline's.
        .variant(Variant::Secondary)
}

pub fn draw(app: &App, session: &str) -> Option<El> {
    let offers = status::offers(app, session);
    // The reserve goes with the row, or it would open onto nothing.
    if offers.is_empty() {
        return None;
    }
    let open = is_open(app, session);
    let off = app.send_held(Some(session)).is_some();
    let buttons = offers.into_iter().map(|offer| press(app, session, offer, off));
    // Pushed down out of its window while shut, and clipped by it.
    let strip = row()
        .key("buttons")
        .max_w_full()
        .h(OPEN - RESERVE)
        .gap(4.0)
        .scroll_x()
        .children(buttons);
    let slid = ui_base::kit::moves(row().child(strip))
        .key("slide")
        .max_w_full()
        .offset(0.0, if open { 0.0 } else { OPEN - RESERVE })
        .offset_motion(SLIDE);
    let (over, within, gone) = (session.to_string(), session.to_string(), session.to_string());
    // What the pointer opens it on stays put and only the buttons move, or the
    // row would shut under the pointer that opened it, and open again, for good.
    let zone = row()
        .key("zone")
        .max_w_full()
        .h(OPEN)
        .items_start()
        .clip_soft(0.0)
        // Takes the press that misses a button, which is not the transcript's.
        .hit()
        .on_hover(|_: &mut App| ())
        .on_hover_change(move |app: &mut App, on, _: &mut Tx| mark(&mut app.part_mut::<Held>().over, &over, on))
        .on_focus_within_change(move |app: &mut App, on, _: &mut Tx| {
            mark(&mut app.part_mut::<Held>().within, &within, on);
        })
        .child(slid);
    let place = row()
        .pin(Some(INSET), Some(RESERVE - OPEN), Some(INSET), None)
        .h(OPEN)
        .child(zone);
    // Out of flow over a fixed reserve: in flow, crossing it on the way to the
    // box would move the composer and the transcript every time.
    let reserve = el()
        .key(format!("handoff/{session}"))
        .w_full()
        .h(RESERVE)
        .shrink_by(0.0)
        .child(place)
        .on_unmount(move |app: &mut App, _: &mut Tx| {
            let held = app.part_mut::<Held>();
            held.over.remove(&gone);
            held.within.remove(&gone);
        });
    Some(reserve)
}

fn press(app: &App, session: &str, offer: Offer, off: bool) -> El {
    let Offer {
        id,
        builtin,
        label,
        prompt,
    } = offer;
    let e = button(app.look(), format!("handoff/{session}/{id}"), builtin, label)
        .disabled(off)
        .build(app.look())
        .shrink_by(0.0);
    if off {
        return e;
    }
    e.on_press(move |app: &mut App, tx: &mut Tx| {
        // Neither label nor prompt is told: a custom one is the reader's own words.
        let feature = builtin.map_or("handoff_custom", Builtin::feature);
        app.act(Action::Report(Report::Feature(feature)), tx);
        app.act(Action::SendPrompt(prompt.clone()), tx);
    })
}
