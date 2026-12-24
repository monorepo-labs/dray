//! How full the model's context is, as a ring at the end of the toolbar
//! (`ContextMeter.tsx`, `contextUsage` in `lib/context.ts`).

use std::f32::consts::{FRAC_PI_2, TAU};

use rune::{El, LineCap, Path, Shape, canvas, row};
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::{App, fade};

/// Where the ring starts being a warning: minutes from compacting, which costs a
/// turn and drops detail the reader may still want.
const TIGHT: f64 = 0.8;

/// 3 of the ring's 24 units, in points: a path's width does not scale with its box.
const STROKE: f32 = 3.0 * 14.0 / 24.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Usage {
    pub used: u64,
    pub max: u64,
}

/// Read back out of the session's own events, newest first. The two halves come
/// from separate ones: a compaction says what it kept, not how large the window is.
pub fn usage(app: &App, session: &str) -> Option<Usage> {
    let events = &app.store.chats.get(session)?.events;
    // `Some(None)` once a compaction has settled it with no figure.
    let mut used: Option<Option<u64>> = None;
    let mut max = None;
    for event in events.iter().rev() {
        match &event.payload {
            P::ContextCompacted {
                post_tokens, aborted, ..
            } if !aborted => {
                used.get_or_insert(*post_tokens);
            }
            P::TurnCompleted { usage: Some(usage), .. } => {
                if let Some(window) = &usage.context_window {
                    used.get_or_insert(Some(window.used_tokens));
                    max.get_or_insert(window.max_tokens);
                }
            }
            _ => {}
        }
        if used.is_some() && max.is_some() {
            break;
        }
    }
    Some(Usage {
        used: used??,
        max: max?,
    })
}

pub fn ring(app: &App, of: Usage) -> El {
    let look = app.look();
    // Past the window on paper, an arc would wrap back to looking empty.
    let full = if of.max > 0 {
        (of.used as f64 / of.max as f64).min(1.0)
    } else {
        0.0
    };
    let percent = (full * 100.0).round();
    let ink = if full >= TIGHT {
        look.c.destructive
    } else {
        look.c.muted_foreground
    };
    let arc = |sweep| Path::arc([12.0, 12.0], 9.0, -FRAC_PI_2, sweep);
    let mut shape = Shape::new()
        .view_box(24.0, 24.0)
        .stroke_path(&arc(TAU), STROKE, LineCap::Butt, fade(ink, 0.25));
    if full > 0.0 {
        shape = shape.stroke_path(&arc(TAU * full as f32), STROKE, LineCap::Round, ink);
    }
    row()
        .key("composer/context")
        .role("img")
        .label(format!("Context {percent}% full"))
        .focusable(true)
        .no_focus_ring()
        .shrink_by(0.0)
        .items_center()
        .px(6.0)
        .child(canvas(shape).size(14.0, 14.0))
        .help(format!("{} / {} · {percent}% used", compact(of.used), compact(of.max)))
}

/// `compactTokens`: 41102 as `41.1k`.
fn compact(n: u64) -> String {
    let short = |n: f64, unit| {
        let n = format!("{n:.1}");
        format!("{}{unit}", n.strip_suffix(".0").unwrap_or(&n))
    };
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => short(n as f64 / 1e3, "k"),
        _ => short(n as f64 / 1e6, "M"),
    }
}
