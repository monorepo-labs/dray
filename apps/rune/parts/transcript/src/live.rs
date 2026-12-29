//! The window over a running turn: its five newest rows, sliding up as one
//! arrives, the oldest fading out under the top edge (`LiveWork`).

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use rune::{Curve, Easing, El, Transition, Tx, col};
use ui_base::App;
use ui_turns::{Item, Transcript as Turns};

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

/// `landing`: the newest row was on screen already, being written. It stands where it did till the
/// window has its new height, or it is cut off and then slides back in. First in a window as high
/// as its rows are: the last words may have come with it, and a line more than was measured.
fn window(heights: &[Option<f32>], landing: Option<Landing>) -> Window {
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
    let landing = landing.filter(|_| arrived == 0 && len > 1);
    let known = len - arrived - usize::from(landing.is_some());
    let first = known.saturating_sub(LIVE_ROWS);
    if landing == Some(Landing::New) {
        return Window {
            from: first,
            above: 0.0,
            offset: 0.0,
            height: None,
        };
    }
    let measured = heights[..first].iter().rev().take_while(|h| h.is_some()).count();
    let from = first - measured.min(LIVE_ROWS);
    Window {
        from,
        above: sum(&heights[..from]),
        offset: sum(&heights[..first]),
        height: (len > LIVE_ROWS).then(|| sum(&heights[first..len]) - GAP),
    }
}

/// How far a reply is that lands in a window where the reader watched it written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Landing {
    New,
    /// Its height is known, and whether the window then slides.
    Laid(bool),
    /// The window has been drawn that high.
    Drawn(bool),
}

/// The message landing in a chat's window.
pub struct Landed {
    id: String,
    /// The window, once it is laid out there.
    key: Rc<str>,
    at: Landing,
}

impl Landed {
    pub fn new(id: String) -> Landed {
        Landed {
            id,
            key: "".into(),
            at: Landing::New,
        }
    }
}

/// How tall a row was last drawn. A call that becomes a group stands where the
/// call did: nothing arrived, so nothing slides.
fn height(heights: &HashMap<String, f32>, item: &Item) -> Option<f32> {
    let of = |key: &str| heights.get(key).copied();
    of(item.key()).or_else(|| item.events().iter().find_map(|e| of(&e.id)))
}

/// A stretch of a running turn: whose chat it is in, and the items it is of.
#[derive(Clone)]
pub struct Stretch {
    pub session: Rc<str>,
    pub turns: Rc<Turns>,
    pub turn: usize,
    pub items: Range<usize>,
    /// Its window's name.
    pub key: Rc<str>,
}

impl Stretch {
    fn rows(&self) -> Vec<&Item> {
        let items = &self.turns.turns[self.turn].work[self.items.clone()];
        items.iter().filter(|i| i.draws()).collect()
    }
}

/// The stretch's items in their window. `draw` draws one.
pub fn live(app: &App, of: &Stretch, draw: impl Fn(&Item) -> El) -> El {
    let state = app.part::<State>().expect("made in init");
    let key = &*of.key;
    let rows = of.rows();
    let heights: Vec<_> = rows.iter().map(|i| height(&state.heights, i)).collect();
    let landing = rows.last().and_then(|i| state.landing_in(&of.session, i.key()));
    let at = window(&heights, landing);
    let slide = state.slides.get(key);
    if let Some(slide) = slide {
        slide.offset.set(at.offset);
    }
    let slides = landing.is_none() && slide.is_some_and(|s| s.eases);
    let anim = if slides {
        Curve::tween(SLIDE, Easing::EASE_OUT)
    } else {
        Curve::Instant
    };
    let hidden = rows.len().saturating_sub(LIVE_ROWS);
    let drawn = rows.iter().enumerate().skip(at.from).map(|(i, item)| {
        let (row, stretch) = (item.key().to_string(), of.clone());
        let arrived = heights[i].is_none() && i + 1 == rows.len();
        let e = col()
            .key(row.clone())
            .w_full()
            .transition(Transition::none())
            .instant_changes()
            .on_layout_tx(move |app: &mut App, [_, y, _, h], tx| {
                app.part_mut::<State>().measured(&stretch, &row, [y, h], arrived, tx);
            })
            .child(draw(item));
        if i < hidden { e.inert() } else { e }
    });
    let inner = col().key("rows").w_full().gap(GAP).children(drawn);
    let Some(height) = at.height else {
        let e = col().key(key).w_full().child(inner);
        return if landing.is_some() && hidden > 0 {
            e.clip_fade_linear(0.0, FADE, 0.0, 0.0)
        } else {
            e
        };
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

/// Whether a window's next move is a slide or a jump, and where its rows stand.
pub struct Slide {
    at: f64,
    eases: bool,
    /// How far up its rows were last drawn, which their layout knows nothing of.
    offset: Cell<f32>,
    /// By row, how far down the app's window, but for that.
    tops: HashMap<String, f32>,
}

impl Default for Slide {
    fn default() -> Slide {
        Slide {
            at: f64::NEG_INFINITY,
            eases: false,
            offset: Cell::new(0.0),
            tops: HashMap::new(),
        }
    }
}

impl State {
    fn measured(&mut self, of: &Stretch, row: &str, [y, tall]: [f32; 2], arrived: bool, tx: &mut Tx) {
        let landed = self.landing_in(&of.session, row) == Some(Landing::New);
        let was = self.heights.insert(row.into(), tall);
        let first = !self.slides.contains_key(&*of.key);
        let slide = self.slides.entry(of.key.to_string()).or_default();
        slide.tops.insert(row.into(), y);
        if was == Some(tall) && !landed {
            // Moved, by a scroll or the slide itself: nothing to draw again.
            tx.live_only();
            return;
        }
        let now = tx.clock();
        let [_, view] = self.scroll.pane(&of.session);
        let inside = self.scroll.window(&of.session, now) == Some(&*of.key);
        if first {
            // Nothing to slide from.
        } else if inside {
            // Sliding, the window would carry a reader who is in it.
            slide.eases = false;
        } else if arrived {
            // Only a row arriving slides. One that opens or grows moves the rest at once.
            (slide.at, slide.eases) = (now, true);
            // No press caused this, and Rune would otherwise land it at once.
            tx.animated();
        } else {
            slide.eases = now - slide.at < f64::from(SLIDE);
        }
        if let Some(at) = self.landed.get_mut(&*of.session).filter(|_| landed) {
            // One that reaches over the window would be carried by it.
            (at.at, at.key) = (Landing::Laid(!first && tall <= view), of.key.clone());
            tx.wake_after(Duration::ZERO);
        }
        if inside {
            self.stay(of, tx);
        }
    }
}

impl State {
    /// How far the message `row` is in landing in a window, if it is.
    fn landing_in(&self, session: &str, row: &str) -> Option<Landing> {
        self.landed.get(session).filter(|l| l.id == row).map(|l| l.at)
    }

    /// Before each frame: takes the replies that landed a frame further. True where one was.
    pub fn land_on(&mut self, tx: &mut Tx) -> bool {
        let mut moved = false;
        self.landed.retain(|_, landed| {
            moved |= landed.at != Landing::New;
            match landed.at {
                Landing::New => true,
                Landing::Laid(eases) => {
                    landed.at = Landing::Drawn(eases);
                    tx.wake_after(Duration::ZERO);
                    true
                }
                Landing::Drawn(eases) => {
                    if let Some(slide) = self.slides.get_mut(&*landed.key) {
                        (slide.at, slide.eases) = (tx.clock(), eases);
                    }
                    tx.animated();
                    false
                }
            }
        });
        moved
    }

    /// Puts a reader in the window `of` back on the row they had, as it moves on. Where all they
    /// saw left it, what follows is put before them.
    fn stay(&self, of: &Stretch, tx: &mut Tx) {
        let rows = of.rows();
        let offset = self.offset(&rows);
        let moves = |s: &Slide| s.offset.get() != offset;
        if !self.slides.get(&*of.key).is_some_and(moves) {
            return;
        }
        let shown = &rows[rows.len().saturating_sub(LIVE_ROWS)..];
        let mut seen = shown
            .iter()
            .filter_map(|i| Some((i.key(), self.stood(&of.session, &of.key, i.key())?)));
        let [_, height] = self.scroll.pane(&of.session);
        match seen.next() {
            // Unlike a scroll, it lets a wheel's easing go on.
            Some((row, y)) if y < height => tx.keep_on_screen(row),
            // Rune puts it there by its layout too.
            Some((row, _)) => tx.scroll_key_to(row, height / 3.0 + offset),
            None => {}
        }
    }

    /// How far up a window over `rows` draws them.
    pub fn offset(&self, rows: &[&Item]) -> f32 {
        let heights: Vec<_> = rows.iter().map(|i| height(&self.heights, i)).collect();
        window(&heights, None).offset
    }

    /// Where the row `row` of the window `key` stood in the reader's view, or under it. `None`
    /// for one over it.
    pub fn stood(&self, session: &str, key: &str, row: &str) -> Option<f32> {
        let [top, _] = self.scroll.pane(session);
        let slide = self.slides.get(key)?;
        let y = slide.tops.get(row)? - slide.offset.get() - top;
        (y + self.heights.get(row)? > 0.0).then_some(y)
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
        let w = window(&[None; 40], None);
        assert_eq!((w.from, w.offset, w.height), (35, 0.0, None));
        let mut then = [None; 40];
        then[35..].fill(H);
        let w = window(&then, None);
        assert_eq!((w.from, w.offset, w.height), (35, 0.0, Some(5.0 * ROW - GAP)));
    }

    #[test]
    fn it_waits_for_a_new_row_then_moves_by_the_one_that_left() {
        let mut rows = vec![H; 5];
        assert_eq!(window(&rows, None).height, None, "five rows are not clipped");
        rows.push(None);
        let waiting = window(&rows, None);
        assert_eq!((waiting.offset, waiting.height), (0.0, Some(5.0 * ROW - GAP)));
        rows[5] = Some(50.0);
        let new = window(&rows, Some(Landing::New));
        assert_eq!((new.from, new.offset), (0, 0.0));
        assert_eq!(new.height, None, "written on screen, it is cut nowhere");
        let laid = window(&rows, Some(Landing::Laid(true)));
        assert_eq!((laid.offset, laid.height), (0.0, Some(6.0 * ROW - GAP + 30.0)));
        let moved = window(&rows, None);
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
        let w = window(&[H; 20], None);
        assert_eq!(w.from, 10);
        assert_eq!((w.above, w.offset), (10.0 * ROW, 15.0 * ROW));
    }
}
