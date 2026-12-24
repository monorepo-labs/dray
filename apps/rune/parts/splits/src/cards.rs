//! The cards of a session's split groups, beside the main one (`SplitPanes.tsx`).

use std::collections::HashMap;

use rune::{Anim, Cursor, Drag, El, Live, Phase, Tx, col, el, memo, row, text};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::icons::lucide;
use ui_base::kit::frame::{Sheet, left_rests, split_host};
use ui_base::kit::{Button, Size, Variant};
use ui_base::{App, Place, View, type_};
use ui_docs::files_key;
use ui_splits::Splits;
use ui_splits::panes::{CARD_MIN, GAP, Group, Key, own_min};

use crate::{State, chat, state, still, trailing};

/// Every card drawn, by its row and its key.
pub type Cards = HashMap<(String, Key), Card>;

pub struct Card {
    /// Where it was last drawn.
    rect: Live<[f32; 4]>,
    /// How many times it was drawn on screen.
    drawn: u64,
}

impl Default for Card {
    fn default() -> Card {
        Card {
            rect: Live::new([0.0; 4]),
            drawn: 0,
        }
    }
}

/// A gap in hand: the two cards either side, and what the left one may be.
pub struct Pull {
    row: String,
    left: Key,
    right: Key,
    /// The left one's width as it was taken, and the two together.
    from: f32,
    pair: f32,
    floors: [f32; 2],
}

/// The session whose browser a row's pages are in: a bot's oldest chat, or itself.
fn browser_of<'a>(app: &'a App, id: &'a str) -> &'a str {
    let bot = app.store.session(id).and_then(|i| app.store.bot_at(&i.cwd));
    let Some(bot) = bot else { return id };
    let its = |i: &&SessionIndexItem| {
        !i.archived && i.routine_run.is_none() && app.store.bot_at(&i.cwd).is_some_and(|b| b.id == bot.id)
    };
    let created = |i: &&SessionIndexItem| ui_base::store::time::millis(&i.created);
    let oldest = app.store.sessions.iter().filter(its).min_by_key(created);
    oldest.map_or(id, |i| &i.session_id)
}

/// The row on screen, where `session`'s browser is the one its pages are in.
pub fn row_of_page(app: &App, session: &str) -> Option<String> {
    let row = crate::row_of(app)?;
    (row == session || browser_of(app, row) == session).then(|| row.into())
}

/// The cards left or right of the main one, with the gaps to them, as one
/// element that takes their share of the width. Those of a group not lit hide
/// on the side they show on, so each keeps its place.
pub fn beside(app: &App, row_id: &str, left: bool) -> Option<El> {
    let panes = &ui_splits::of(app)?.panes;
    let on_side = |g: &'_ Group| g.beside()[!left as usize].to_vec();
    let lit = panes.lit_group(row_id);
    let cards = lit.map(on_side).unwrap_or_default();
    let resting = panes.groups(row_id).iter();
    let resting = resting.filter(|g| lit.map(|l| &l.lead) != Some(&g.lead));
    let resting: Vec<Key> = resting.flat_map(on_side).collect();
    if cards.is_empty() && resting.is_empty() {
        return None;
    }
    let resting = resting.iter().map(|key| card(app, row_id, key, false));
    // The one key either way: under another a card at rest is made again as it is lit.
    let line = still(row().key(if left { "split-cards/left" } else { "split-cards/right" }));
    let line = line.child_exit_motion(Anim::INSTANT);
    let Some(lit) = lit.filter(|_| !cards.is_empty()) else {
        if left {
            left_rests();
        }
        return Some(line.hidden(true).children(resting));
    };
    let gaps = cards.len() as f32 * GAP;
    let shares: f32 = cards.iter().map(|k| panes.weight(row_id, k)).sum();
    let floors: f32 = cards.iter().map(|k| own_min(k)).sum();
    let mut line = line.grow(shares).flex_basis(gaps).min_w(floors + gaps).min_h(0.0);
    for key in &cards {
        let at = lit.keys.iter().position(|k| k == key).unwrap_or_default();
        let shown = card(app, row_id, key, true);
        line = if left {
            let next = &lit.keys[at + 1];
            line.child(shown).child(gap(app, row_id, key, next))
        } else {
            let before = &lit.keys[at - 1];
            line.child(gap(app, row_id, before, key)).child(shown)
        };
    }
    Some(line.children(resting))
}

fn card(app: &App, row_id: &str, key: &Key, shown: bool) -> El {
    let look = app.look();
    // A page closes from its own address bar.
    let header = (!key.starts_with("page:")).then(|| header(app, row_id, key));
    let (rect, version) = {
        let mut cards = state(app).cards.borrow_mut();
        let held = cards.entry((row_id.into(), key.clone())).or_default();
        held.drawn += shown as u64;
        (held.rect.clone(), held.drawn)
    };
    // Built each time while it shows. At rest what was last built stands, so
    // nothing in it reads until its group is lit again.
    let body = memo::memo_unverified(format!("split-body/{row_id}/{key}"), version, || {
        let floated = (!shown).then(|| app.take_layer());
        let body = col().w_full().grow(1.0).min_h(0.0).children(body(app, row_id, key));
        // A menu left open in one off screen would float over the one that is on.
        if let Some(floated) = floated {
            app.take_layer();
            app.float(|layer| *layer = floated);
        }
        body
    });
    let content = col()
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .children(header)
        .child(body);
    let weight = ui_splits::of(app).map_or(1.0, |s| s.panes.weight(row_id, key));
    still(Sheet::new(content).build(look))
        .key(format!("split/{key}"))
        .grow(weight)
        .min_w(own_min(key))
        .hidden(!shown)
        .drawn_rect_into(&rect)
}

fn body(app: &App, row_id: &str, key: &str) -> Option<El> {
    if let Some(page) = key.strip_prefix("page:") {
        return app.draw(Place::WebPane(browser_of(app, row_id), page.parse().ok()?));
    }
    // Read here; the composer sends to the main view's session.
    if let Some(task) = key.strip_prefix("task:") {
        return chat(app, task);
    }
    match key {
        "changes" => app.draw(Place::View(View::Changes, row_id)),
        _ => app.draw(Place::TabBody(row_id, key)),
    }
}

fn header(app: &App, row_id: &str, key: &str) -> El {
    let look = app.look();
    let muted = look.c.muted_foreground;
    let head = ui_splits::of(app).and_then(|s| s.panes.head(row_id, key));
    let label = head.map(|h| h.label.clone()).unwrap_or_default();
    // A markdown file's Read/Edit and Save, which the titlebar draws only for
    // the file in the main view.
    let file = key.strip_prefix("file:");
    let controls = file.map(|path| {
        let controls = ui_docs::controls(app, &files_key(row_id), path);
        trailing(row().items_center().gap(4.0).children(controls)).key("controls")
    });
    let (of, closes) = (row_id.to_string(), key.to_string());
    let close = Button::new(format!("split/{key}/close"))
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .name("Close pane")
        .icon(&lucide::X)
        .rest_ink(muted)
        .build(look)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            tx.instant();
            app.part_mut::<Splits>().panes.remove(&of, &closes);
        });
    row()
        .key(format!("split/{key}/header"))
        .w_full()
        .h(32.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .pb(1.0)
        .color(muted)
        .children(head.map(|h| h.icon.clone()))
        .child(text(label).key("name").font(type_::UI).color(muted).truncate())
        // Two of them share it, so a file's controls float between its name and
        // the close, as React has them.
        .children(controls)
        .child(trailing(close).key("end"))
        .child(
            el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                .key("hairline")
                .h(1.0)
                .fill(look.c.hairline),
        )
}

/// The frame between two cards, dragged to trade width between them.
fn gap(app: &App, row_id: &str, left: &Key, right: &Key) -> El {
    let (of, l, r) = (row_id.to_string(), left.clone(), right.clone());
    // Wider than the gap it sits in, so it is not a 6px target.
    let handle = el()
        .key(format!("split-gap/{left}|{right}/handle"))
        .pin(Some(-4.0), Some(0.0), Some(-4.0), Some(0.0))
        .paint_order(3)
        .cursor(Cursor::ResizeColumn)
        .on_drag(move |app: &mut App, d: &mut Drag, tx: &mut Tx| match d.phase {
            Phase::Down => {
                take(app, &of, &l, &r);
                tx.set_cursor(Some(Cursor::ResizeColumn));
                tx.instant();
            }
            Phase::Move => {
                pull(app, d.dx);
                tx.instant();
            }
            Phase::Up => {
                app.part_mut::<State>().gap = None;
                tx.set_cursor(None);
            }
        });
    still(el().key(format!("split-gap/{left}|{right}")))
        .w(GAP)
        .h_full()
        .shrink_by(0.0)
        .paint_order(1)
        .fill(app.look().frame_scrim())
        .child(handle)
}

/// Every card's width as drawn, the main one's being what the others leave.
fn widths(app: &App, row_id: &str) -> Option<Vec<(Key, f32)>> {
    let lit = ui_splits::of(app)?.panes.lit_group(row_id)?;
    let held = state(app).cards.borrow();
    let mut widths = Vec::new();
    for key in lit.members() {
        let [_, _, w, _] = held.get(&(row_id.into(), key.clone()))?.rect.get();
        widths.push((key.clone(), w));
    }
    let taken: f32 = widths.iter().map(|(_, w)| w + GAP).sum();
    widths.push((lit.lead.clone(), split_host()[2] - taken));
    // Not on screen yet, so there is nothing to measure.
    widths.iter().all(|(_, w)| *w > 0.0).then_some(widths)
}

/// Every card on screen is set to its measured width first, so the rest hold
/// still and keep their shares as the window resizes.
fn take(app: &mut App, row_id: &str, left: &Key, right: &Key) {
    let Some(widths) = widths(app, row_id) else { return };
    let of = |key: &Key| widths.iter().find(|(k, _)| k == key).map(|(_, w)| *w);
    let Some((l, r)) = of(left).zip(of(right)) else { return };
    app.part_mut::<State>().gap = Some(Pull {
        row: row_id.into(),
        left: left.clone(),
        right: right.clone(),
        from: l,
        pair: l + r,
        floors: [left, right].map(|k| own_min(k).max(CARD_MIN)),
    });
    app.part_mut::<Splits>().panes.set_weights(row_id, widths);
}

fn pull(app: &mut App, by: f32) {
    let Some(held) = &state(app).gap else { return };
    let Some(width) = traded(held.from, held.pair, held.floors, by) else {
        return;
    };
    let next = [(held.left.clone(), width), (held.right.clone(), held.pair - width)];
    let row = held.row.clone();
    app.part_mut::<Splits>().panes.set_weights(&row, next);
}

/// The left card's width with the gap moved `by`. Neither goes under its floor,
/// and two that cannot both keep theirs stay as they are.
pub fn traded(from: f32, pair: f32, [left, right]: [f32; 2], by: f32) -> Option<f32> {
    let (lo, hi) = (left, pair - right);
    (lo <= hi).then(|| (from + by).clamp(lo, hi))
}
