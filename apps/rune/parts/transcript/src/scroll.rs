//! Where the chat is scrolled to (`Chat.tsx`): it follows its end, keeps the
//! place of a reader who left it, and reads further back as they near the top.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use rune::{El, ScrollAnchor, ScrollPos, ScrollSource, Transition, Tx, row};
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P};
use ui_base::dray_core::store::SessionStatus;
use ui_base::icons::lucide;
use ui_base::kit::{Button, SHADOW_SM, Size, Tip, Variant};
use ui_base::theme::{SCROLL_BAR, too_tall};
use ui_base::{App, Shortcut, follows, hint, is_opening, shell::COLUMN};
use ui_turns::Transcript as Turns;

use crate::State;

/// How close to the end counts as being at it, for the pin and the button alike.
const AT_END: f32 = 40.0;

/// How many turns a chat back at its end keeps.
const WINDOW_TURNS: usize = 24;

/// Where a chat was left: the row at the top of the view, and how far its top
/// sat below the edge.
type Spot = (String, f32);

/// Every chat's own: a grid draws several at once.
#[derive(Default)]
pub struct Scrolls {
    chats: HashMap<String, Scroll>,
    /// The pane last laid out, for a chat that has had no layout yet.
    width: f32,
}

#[derive(Default)]
pub struct Scroll {
    /// Where it was left, scrolled up. One followed at its end has none.
    spot: Option<Spot>,
    /// The rows in view then, and where each stood.
    seen: Vec<Spot>,
    /// The chat is away from its end.
    pub up: bool,
    /// The chat is shorter than its pane. Rare, so the bar keeps its room till told.
    fits: bool,
    /// How far it could scroll, in what height, as last heard.
    range: [f32; 2],
    /// The pane as last heard.
    pane: [f32; 2],
    /// The pane's width, 0 before its first layout.
    width: f32,
    /// The pane's top in the window.
    top: f32,
    /// The row drawn for the newest prompt sent from here.
    sent: String,
    /// A glide of ours runs till then, and its frames are not the reader's.
    gliding: f64,
    /// When the reader last moved it in a turn's work, and that turn as they saw it.
    moving: Option<(f64, Rc<Turns>)>,
}

impl Scrolls {
    /// The chat's own, `None` before it was first shown.
    pub fn of(&self, id: &str) -> Option<&Scroll> {
        self.chats.get(id)
    }

    /// [`Scrolls::of`], made where there is none.
    pub fn of_mut(&mut self, id: &str) -> &mut Scroll {
        self.chats.entry(id.into()).or_default()
    }

    /// Whether the reader, scrolled up in the chat, has its row `row` in view.
    pub fn shows(&self, id: &str, row: &str) -> bool {
        self.of(id)
            .is_some_and(|s| s.up && s.seen.iter().any(|(seen, _)| seen == row))
    }

    /// The row at the top of the view at `now`, for a reader who scrolled up in the chat. `None`
    /// while a jump takes them elsewhere, which putting them back would end.
    fn top_row(&self, id: &str, now: f64) -> Option<&str> {
        let s = self.of(id).filter(|s| s.up && now >= s.gliding)?;
        s.seen.first().map(|(row, _)| row.as_str())
    }

    /// The window over a turn's work that the reader's view starts in at `now`. Its fold's line
    /// over it is no place of theirs: that stands wherever the work goes.
    pub fn window(&self, id: &str, now: f64) -> Option<&str> {
        let top = self.top_row(id, now)?;
        let Some(fold) = top.strip_suffix("/fold") else {
            return top.strip_suffix("/live");
        };
        let (next, _) = self.of(id)?.seen.get(1)?;
        (next.strip_suffix("/live") == Some(fold)).then_some(fold)
    }

    /// The turn as it was drawn, for a reader whose scroll in its work has not come to rest.
    pub fn moving(&self, id: &str, now: f64) -> Option<Rc<Turns>> {
        let (at, turns) = self.of(id)?.moving.as_ref()?;
        (now - at < STILL).then(|| turns.clone())
    }

    /// Lets go of the turns whose chats came to rest: they may be long gone from the store.
    pub fn forget_rested(&mut self, now: f64) {
        for scroll in self.chats.values_mut() {
            scroll.moving.take_if(|(at, _)| now - *at >= STILL);
        }
    }

    /// The turn whose work the reader scrolls in went on, and is drawn so.
    pub fn went_on(&mut self, id: &str, turns: &Rc<Turns>) {
        if let Some((_, drawn)) = self.chats.get_mut(id).and_then(|s| s.moving.as_mut()) {
            *drawn = turns.clone();
        }
    }

    /// Whether the reader sees nothing under the window `window`.
    pub fn fills(&self, id: &str, window: &str) -> bool {
        let last = self.of(id).and_then(|s| s.seen.last());
        last.is_some_and(|(row, _)| row.strip_suffix("/live") == Some(window))
    }

    /// Where the row `row` stood in the chat's view, if it was in it.
    pub fn stood(&self, id: &str, row: &str) -> Option<f32> {
        let mut seen = self.of(id)?.seen.iter();
        seen.find_map(|(name, y)| (name == row).then_some(*y))
    }

    /// Where the chat's pane starts in the window, and how high it is.
    pub fn pane(&self, id: &str) -> [f32; 2] {
        self.of(id).map_or([0.0; 2], |s| [s.top, s.range[1]])
    }

    /// What the bar takes from the chat's pane.
    pub fn gutter(&self, id: &str) -> f32 {
        let scroller = key(id);
        let over = too_tall(&scroller, &format!("{scroller}/rows"), PAD);
        if over.unwrap_or_else(|| self.of(id).is_none_or(|s| !s.fits)) {
            SCROLL_BAR
        } else {
            0.0
        }
    }

    /// The chat's pane's width, 0 before any layout.
    pub fn width(&self, id: &str) -> f32 {
        let own = self.of(id).map_or(0.0, |s| s.width);
        if own > 0.0 { own } else { self.width }
    }

    /// The chat's pane was laid out from `top` down, this wide. True where the width is news.
    pub fn laid_out(&mut self, id: &str, top: f32, width: f32) -> bool {
        self.width = width;
        let own = self.of_mut(id);
        own.top = top;
        std::mem::replace(&mut own.width, width) != width
    }

    /// The reading column's width in the chat's pane, `laid` wide or as it last was.
    pub fn column(&self, id: &str, laid: Option<f32>) -> f32 {
        match laid.unwrap_or_else(|| self.width(id)) {
            w if w > 0.0 => (w - self.gutter(id)).min(COLUMN) - 48.0,
            _ => COLUMN - 48.0,
        }
    }
}

fn of_mut<'a>(app: &'a mut App, id: &str) -> &'a mut Scroll {
    app.part_mut::<State>().scroll.of_mut(id)
}

/// What a chat leaves over its first row and under its last.
pub const PAD: f32 = 24.0;

/// The scroller's key.
pub fn key(id: &str) -> String {
    ui_base::chat_scroller(id)
}

/// A chat coming on screen opens at its end, or where the reader left it.
pub fn shown(app: &mut App, id: &str, tx: &mut Tx) {
    follows(app, id);
    let scroll = of_mut(app, id);
    scroll.up = scroll.spot.is_some();
    (scroll.range, scroll.gliding) = ([0.0; 2], 0.0);
    if let Some((row, at)) = &scroll.spot {
        tx.scroll_key_to(row.clone(), *at);
    }
}

/// A chat not heard moving for this long stands still.
const STILL: f64 = 0.08;

/// The longest a glide is taken to last.
const GLIDE: f64 = 1.5;

/// Lets go of the end for a jump up the chat, which would otherwise be pulled
/// back to it as the rows it mounts take their height.
pub fn leave_end(app: &mut App, id: &str, tx: &mut Tx) {
    of_mut(app, id).gliding = tx.clock() + GLIDE;
    tx.release_stick_bottom(key(id));
}

/// What a move of the view asks for.
#[derive(Debug, PartialEq)]
enum Moved {
    /// Back to the end: something landed under a reader who was at it.
    Pin,
    /// The button or the bar's room came or went.
    Redraw,
    Nothing,
}

impl Scroll {
    /// Whether it holds on to a turn, as only one still moving should.
    #[cfg(test)]
    pub fn keeps_a_turn(&self) -> bool {
        self.moving.is_some()
    }

    /// The view stands `at` of `max`, in a pane this high.
    fn heard(&mut self, at: f32, max: f32, height: f32, by_hand: bool) -> Moved {
        let resized = self.range != [max, height];
        self.range = [max, height];
        // Rune follows from the very end alone, so a reader a little short of it
        // would be left behind by whatever lands next.
        if resized && !self.up && !by_hand && max - at > 0.5 {
            return Moved::Pin;
        }
        let was = (self.up, self.fits);
        self.up = max - at >= AT_END;
        self.fits = max <= 0.5;
        if was == (self.up, self.fits) {
            Moved::Nothing
        } else {
            Moved::Redraw
        }
    }
}

/// The view moved, or what it moves in changed size.
pub fn moved(app: &mut App, id: &str, pos: ScrollPos, tx: &mut Tx) {
    let ([_, at], [_, max], [_, height]) = (pos.offset, pos.max, pos.viewport);
    let by_hand = matches!(
        pos.source,
        ScrollSource::Direct | ScrollSource::Momentum | ScrollSource::EdgeReturn
    );
    let scroll = of_mut(app, id);
    let was_up = scroll.up;
    if by_hand {
        scroll.gliding = 0.0;
    }
    move_on(app, id, by_hand, tx);
    let opening = is_opening(app, id);
    let scroll = of_mut(app, id);
    // A pane of another size moves the end too, and that is no row opening.
    let opening = std::mem::replace(&mut scroll.pane, pos.viewport) == pos.viewport && opening;
    let stays = by_hand || opening || tx.clock() < scroll.gliding;
    match scroll.heard(at, max, height, stays) {
        Moved::Pin => return tx.scroll_to_bottom_instant(key(id)),
        Moved::Redraw => {}
        Moved::Nothing => tx.live_only(),
    }
    if was_up && !scroll.up {
        let_go(app, id);
    }
    let scroll = of_mut(app, id);
    if scroll.up {
        let id = id.to_string();
        tx.read_anchors(
            format!("{}/rows", key(&id)),
            usize::MAX,
            move |app: &mut App, rows, tx| {
                let place = |row: ScrollAnchor| (row.key.clone(), row.viewport_relative_start() as f32);
                let seen: Vec<Spot> = rows.into_iter().map(place).collect();
                if let Some(top) = seen.first() {
                    let scroll = of_mut(app, &id);
                    (scroll.spot, scroll.seen) = (Some(top.clone()), seen);
                }
                tx.live_only();
            },
        );
    } else {
        scroll.spot = None;
        scroll.seen.clear();
    }
    if at < height {
        app.read_older(id);
    }
}

/// Notes that the reader turns the wheel over the chat. It moves a frame or so later, and what is
/// put back in between would stop it.
pub fn wheeled(app: &mut App, id: &str, tx: &mut Tx) {
    move_on(app, id, true, tx);
    tx.live_only();
}

/// Notes that the chat moves, where the reader is in a turn's work.
fn move_on(app: &mut App, id: &str, by_hand: bool, tx: &mut Tx) {
    let now = tx.clock();
    let state = app.part::<State>().expect("made in init");
    let held = state.still.contains_key(id);
    let within = by_hand && !held && state.scroll.window(id, now).is_some();
    let turns = within.then(|| app.transcript(id)).flatten();
    let moving = &mut of_mut(app, id).moving;
    if by_hand && !held {
        *moving = turns.map(|turns| (now, turns));
        if moving.is_some() {
            // No frame comes by itself to let go of it.
            tx.wake_after(Duration::from_secs_f64(STILL + 0.02));
        }
    } else if held && let Some((at, _)) = moving {
        // Not by hand alone: a glide to the end would stop too, put back as the work folds.
        *at = now;
    }
}

/// Drops the pages read above the last turns, for a chat back at its end: read
/// back whole and left, it holds its tail again.
fn let_go(app: &mut App, id: &str) {
    let chat = app.store.chats.get(id);
    let Some(from) = chat.and_then(|c| last_turns(&c.events, WINDOW_TURNS)) else {
        return;
    };
    app.chats(|store| store.drop_older(id, Some(&from)));
}

/// The prompt opening the oldest of the last `turns` turns (`lastTurns`), or
/// `None` with fewer held. A queued one opens none: it lands inside a turn.
fn last_turns(events: &[Arc<AgentEvent>], turns: usize) -> Option<String> {
    let opens =
        |e: &&Arc<AgentEvent>| e.subagent.is_none() && matches!(e.payload, P::UserMessage { queued: false, .. });
    let opening = events.iter().skip(1).rev().filter(opens).nth(turns - 1);
    opening.map(|e| e.id.clone())
}

/// Back to the end, and following it again. At once while a turn runs: what
/// lands meanwhile would cut a glide short of it.
pub fn to_end(app: &mut App, id: &str, tx: &mut Tx) {
    follows(app, id);
    of_mut(app, id).gliding = 0.0;
    if app.store.status_of(id) == SessionStatus::InProgress {
        if std::mem::take(&mut of_mut(app, id).up) {
            let_go(app, id);
        }
        tx.scroll_to_bottom_instant(key(id));
    } else {
        tx.scroll_to_bottom(key(id));
    }
}

/// A prompt sent from here brings the view to it, wherever the reader had left
/// it. The real one replacing its row, or a refusal taking it back, does not.
pub fn sent(app: &mut App, id: &str, row: String, tx: &mut Tx) {
    let scroll = of_mut(app, id);
    if scroll.sent != row {
        (scroll.sent, scroll.gliding) = (row, 0.0);
        scroll.spot = None;
        // One already at the end holds only what fills the pane.
        if std::mem::take(&mut scroll.up) {
            let_go(app, id);
        }
        follows(app, id);
        tx.scroll_to_bottom_instant(key(id));
    }
}

/// The button back to the end, over the foot of the pane. `None` at the end.
pub fn button(app: &App, id: &str) -> Option<El> {
    if !app.part::<State>()?.scroll.of(id)?.up {
        return None;
    }
    let look = app.look();
    let (of, name) = (id.to_string(), format!("to-end/{id}"));
    let button = Button::new(name.as_str())
        .name("Scroll to bottom")
        .icon(&lucide::ARROW_DOWN)
        .variant(Variant::Secondary)
        .size(Size::IconSm)
        .shadow(&SHADOW_SM)
        .build(look)
        .radius(14.0)
        .border(1.0, look.c.border)
        .wheel_scrolls(key(id))
        .on_press(move |app: &mut App, tx: &mut Tx| to_end(app, &of, tx));
    let tip = Tip::new("Scroll to bottom").keys(hint(app, &[Shortcut::ChatBottom]));
    Some(
        row()
            .key("to-end-row")
            .transition(Transition::none())
            .pin(Some(0.0), None, Some(0.0), Some(16.0))
            .justify_center()
            .child(app.tip(&name, button, tip)),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn said(id: &str, queued: bool, inside: bool) -> Arc<AgentEvent> {
        let mut event = json!({
            "id": id, "seq": 0, "sessionId": "s", "harness": "claude_code", "ts": "2026-01-01T00:00:00Z",
            "payload": { "type": "user_message", "text": id, "images": [], "queued": queued },
        });
        if inside {
            event["subagent"] = json!({ "id": "a", "label": null });
        }
        Arc::new(serde_json::from_value(event).unwrap())
    }

    #[test]
    fn the_last_turns_are_counted_by_the_prompts_opening_them() {
        let events = [
            said("a", false, false),
            said("b", false, false),
            said("held", true, false),
            said("c", false, false),
            said("in", false, true),
        ];
        assert_eq!(last_turns(&events, 1).as_deref(), Some("c"));
        assert_eq!(
            last_turns(&events, 2).as_deref(),
            Some("b"),
            "a queued prompt cuts nothing"
        );
        assert_eq!(last_turns(&events, 3), None, "nothing stands above the first");
    }

    #[test]
    fn a_reader_near_the_end_is_kept_at_it() {
        let mut s = Scroll::default();
        assert_eq!(s.heard(1000.0, 1000.0, 700.0, false), Moved::Nothing);
        assert_eq!(s.heard(980.0, 1000.0, 700.0, true), Moved::Nothing, "their own nudge");
        assert_eq!(s.heard(980.0, 1200.0, 700.0, false), Moved::Pin);
        assert_eq!(s.heard(1200.0, 1200.0, 700.0, false), Moved::Nothing);
        assert_eq!(s.heard(1200.0, 1300.0, 600.0, false), Moved::Pin, "a shorter pane too");
    }

    #[test]
    fn a_reader_further_up_is_left_alone() {
        let mut s = Scroll::default();
        s.heard(1000.0, 1000.0, 700.0, false);
        assert_eq!(s.heard(961.0, 1000.0, 700.0, true), Moved::Nothing);
        assert_eq!(s.heard(960.0, 1000.0, 700.0, true), Moved::Redraw, "the button shows");
        assert_eq!(s.heard(960.0, 5000.0, 700.0, false), Moved::Nothing);
        assert_eq!(s.heard(4970.0, 5000.0, 700.0, true), Moved::Redraw, "and goes");
        assert_eq!(s.heard(4970.0, 5100.0, 700.0, false), Moved::Pin);
    }

    #[test]
    fn a_reader_on_their_way_to_a_message_is_held_nowhere() {
        let mut s = Scrolls::default();
        let chat = s.of_mut("a");
        chat.seen = vec![("t/0/live".into(), 0.0)];
        assert_eq!(s.top_row("a", 5.0), None, "at the end");
        s.of_mut("a").up = true;
        assert_eq!(s.top_row("a", 5.0), Some("t/0/live"));
        s.of_mut("a").gliding = 6.0;
        assert_eq!(s.top_row("a", 5.0), None);
        assert_eq!(s.top_row("a", 6.0), Some("t/0/live"));
    }

    #[test]
    fn a_chat_shorter_than_its_pane_gives_the_bar_no_room() {
        let mut s = Scrolls::default();
        assert_eq!(s.gutter("a"), SCROLL_BAR);
        assert_eq!(s.of_mut("a").heard(0.0, 0.0, 700.0, false), Moved::Redraw);
        assert_eq!((s.gutter("a"), s.gutter("b")), (0.0, SCROLL_BAR), "its own pane alone");
        assert!(s.laid_out("a", 0.0, 600.0));
        assert_eq!(s.column("a", None), 552.0);
        s.of_mut("a").heard(20.0, 20.0, 700.0, false);
        assert_eq!(s.column("a", None), 544.0);
        assert_eq!(s.width("b"), 600.0, "till it is laid out itself");
        s.laid_out("b", 0.0, 400.0);
        assert_eq!((s.width("a"), s.width("b")), (600.0, 400.0));
    }
}
