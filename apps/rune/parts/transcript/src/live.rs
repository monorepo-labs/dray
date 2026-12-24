//! The window over a running turn: its five newest rows, sliding up as one
//! arrives, the oldest fading out under the top edge (`LiveWork`).

use std::collections::HashMap;

use rune::{Curve, Easing, El, Transition, Tx, col};
use ui_base::App;
use ui_turns::Item;

use crate::State;
use crate::rows::{GAP, LIVE_ROWS};

const SLIDE: f32 = 0.3;
const FADE: f32 = 48.0;

/// Where the window stands, off the rows whose heights are known. A row that
/// just arrived has none until it is laid out, and the window waits for it.
#[derive(Debug, PartialEq)]
struct Window {
    /// The first row drawn: a few above the window, for the slide to cross.
    from: usize,
    /// How far down the first drawn row sits, and how far up all of them moved.
    above: f32,
    offset: f32,
    /// `None` takes the rows' own height.
    height: Option<f32>,
}

fn window(heights: &[Option<f32>]) -> Window {
    let len = heights.len();
    let sum = |rows: &[Option<f32>]| rows.iter().flatten().map(|h| h + GAP).sum::<f32>();
    let arrived = heights.iter().rev().take_while(|h| h.is_none()).count();
    // Opened here, or away while it ran: nothing to slide from.
    if arrived >= LIVE_ROWS || arrived == len {
        return Window {
            from: len.saturating_sub(LIVE_ROWS),
            above: 0.0,
            offset: 0.0,
            height: None,
        };
    }
    let known = len - arrived;
    let first = known.saturating_sub(LIVE_ROWS);
    let measured = heights[..first].iter().rev().take_while(|h| h.is_some()).count();
    let from = first - measured.min(LIVE_ROWS);
    Window {
        from,
        above: sum(&heights[..from]),
        offset: sum(&heights[..first]),
        height: (len > LIVE_ROWS).then(|| sum(&heights[first..known]) - GAP),
    }
}

/// How tall a row was last drawn. A call that becomes a group stands where the
/// call did: nothing arrived, so nothing slides.
fn height(heights: &HashMap<String, f32>, item: &Item) -> Option<f32> {
    let of = |key: &str| heights.get(key).copied();
    of(item.key()).or_else(|| item.events().iter().find_map(|e| of(&e.id)))
}

/// `items` in their window. `key` names the stretch; `draw` draws one.
pub fn live(app: &App, items: &[Item], key: &str, draw: impl Fn(&Item) -> El) -> El {
    let state = app.part::<State>().expect("made in init");
    let rows: Vec<&Item> = items.iter().filter(|i| i.draws()).collect();
    let heights: Vec<_> = rows.iter().map(|i| height(&state.heights, i)).collect();
    let at = window(&heights);
    let slides = state.slides.get(key).is_some_and(|s| s.eases);
    let anim = if slides {
        Curve::tween(SLIDE, Easing::EASE_OUT)
    } else {
        Curve::Instant
    };
    let hidden = rows.len().saturating_sub(LIVE_ROWS);
    let drawn = rows.iter().enumerate().skip(at.from).map(|(i, item)| {
        let (row, stretch) = (item.key().to_string(), key.to_string());
        let arrived = heights[i].is_none() && i + 1 == rows.len();
        let e = col()
            .key(row.clone())
            .w_full()
            .transition(Transition::none())
            .instant_changes()
            .on_layout_tx(move |app: &mut App, [_, _, _, h], tx| {
                app.part_mut::<State>().measured(&stretch, &row, h, arrived, tx);
            })
            .child(draw(item));
        if i < hidden { e.inert() } else { e }
    });
    let inner = col().key("rows").w_full().gap(GAP).children(drawn);
    let Some(height) = at.height else {
        return col().key(key).w_full().child(inner);
    };
    let inner = inner
        .absolute(0.0, 0.0)
        .pt(at.above)
        .offset(0.0, -at.offset)
        .offset_motion(anim);
    col()
        .key(key)
        .w_full()
        .animated_changes()
        .animated_height(height, anim)
        .clip_fade_linear(0.0, FADE, 0.0, 0.0)
        .child(inner)
}

/// Whether a window's next move is a slide or a jump.
#[derive(Default)]
pub struct Slide {
    at: f64,
    eases: bool,
}

impl State {
    fn measured(&mut self, stretch: &str, row: &str, height: f32, arrived: bool, tx: &mut Tx) {
        let was = self.heights.insert(row.into(), height);
        if was == Some(height) {
            // Moved, by a scroll or the slide itself: nothing to draw again.
            tx.live_only();
            return;
        }
        let now = tx.clock();
        match self.slides.get_mut(stretch) {
            // Only a row arriving slides. One that opens or grows moves the rest at once.
            Some(slide) if arrived => {
                *slide = Slide { at: now, eases: true };
                // No press caused this, and Rune would otherwise land it at once.
                tx.animated();
            }
            Some(slide) => slide.eases = now - slide.at < f64::from(SLIDE),
            None => {
                self.slides.insert(
                    stretch.into(),
                    Slide {
                        at: f64::NEG_INFINITY,
                        eases: false,
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Arc;

    use serde_json::json;
    use ui_base::store::fixture::event_json;

    use super::*;

    const H: Option<f32> = Some(20.0);
    const ROW: f32 = 20.0 + GAP;

    #[test]
    fn a_window_opens_on_the_newest_rows_with_nothing_to_slide_from() {
        let w = window(&[None; 40]);
        assert_eq!((w.from, w.offset, w.height), (35, 0.0, None));
        let mut then = [None; 40];
        then[35..].fill(H);
        let w = window(&then);
        assert_eq!((w.from, w.offset, w.height), (35, 0.0, Some(5.0 * ROW - GAP)));
    }

    #[test]
    fn it_waits_for_a_new_row_then_moves_by_the_one_that_left() {
        let mut rows = vec![H; 5];
        assert_eq!(window(&rows).height, None, "five rows are not clipped");
        rows.push(None);
        let waiting = window(&rows);
        assert_eq!((waiting.offset, waiting.height), (0.0, Some(5.0 * ROW - GAP)));
        rows[5] = Some(50.0);
        let moved = window(&rows);
        assert_eq!((moved.from, moved.offset), (0, ROW));
        assert_eq!(moved.height, Some(5.0 * ROW - GAP + 30.0));
    }

    #[test]
    fn a_call_that_becomes_a_group_keeps_its_height() {
        let calls = |n: usize| {
            let call = |i| {
                let p = json!({ "type": "tool_call_started", "callId": format!("c{i}"), "name": "Read",
                    "toolType": "file_read", "input": { "file_path": format!("/{i}") }, "rawInput": null, "title": null });
                Arc::new(serde_json::from_value(event_json("s", &format!("e{i}"), i, p)).expect("an event"))
            };
            let events: Vec<_> = (0..n as u64).map(call).collect();
            let turns = ui_turns::Transcript::build(&events, true, &HashSet::new());
            turns.turns[0].work[0].clone()
        };
        let (one, group) = (calls(1), calls(2));
        assert_ne!(one.key(), group.key());
        let drawn = HashMap::from([(one.key().to_string(), 20.0)]);
        assert_eq!(height(&drawn, &group), H);
    }

    #[test]
    fn dropping_a_row_far_above_leaves_the_rest_where_they_were() {
        let w = window(&[H; 20]);
        assert_eq!(w.from, 10);
        assert_eq!((w.above, w.offset), (10.0 * ROW, 15.0 * ROW));
    }
}
