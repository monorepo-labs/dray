//! Every task a bot handed out, at any depth, grouped by what the reader can
//! do about each. They run hidden from the sidebar, so this is where they are
//! found and handled.

use std::collections::HashMap;

use rune::{El, TextStyle, Tx, col, el, row, text};
use ui_base::kit::{Button, Size, Variant};
use ui_base::{App, Place, fade, type_};

use crate::rails::{indent, rails};
use crate::{State, groups, menu, pr_of, row as task, state};
use ui_base::store::crew::CrewRow;

/// `--panel-foot`: the room a bot's pane keeps for the band its views switch on.
const FOOT: f32 = 30.0;

pub fn panel(app: &App, id: &str) -> El {
    let look = app.look();
    let rows = app.store.crew_of(id);
    let scroller = col().w_full().grow(1.0).min_h(0.0).pb(FOOT);
    let scrolls = |e| app.scrolls(format!("tasks/{id}"), 0.0, e);
    let under = app.draw(Place::BotRuns(id));
    if rows.is_empty() {
        let note = text("Nothing handed off yet. Work this bot starts shows up here.")
            .font(type_::UI)
            .color(look.c.muted_foreground)
            .wrap();
        let note = row().w_full().px(12.0).py(24.0).child(note.shrink());
        return scrolls(scroller.child(note).children(under));
    }

    let (top, kids) = groups::nest(&rows);
    let mut out = Vec::new();
    for (i, (state, rows)) in groups::groups(&top, |r| pr_of(app, r)).into_iter().enumerate() {
        if i > 0 {
            out.push(el().key(format!("gap/{state:?}")).h(16.0).w_full());
        }
        out.extend(state.label().map(|label| heading(app, label, rows.len())));
        for row in rows {
            draw(app, row, &kids, &mut Vec::new(), &mut out);
        }
    }
    menu::float(app, &rows);
    let list = col().role("list").label("Tasks").w_full().px(4.0).py(8.0).children(out);
    scrolls(scroller.child(list).children(under))
}

/// A task, then its subtasks wherever it files, one step in. `guides` says, per
/// level above, whether that line carries on below. Subtasks past the first
/// few fold behind a last row.
fn draw<'a>(
    app: &App,
    row: &CrewRow<'a>,
    kids: &HashMap<&'a str, Vec<&CrewRow<'a>>>,
    guides: &mut Vec<bool>,
    out: &mut Vec<El>,
) {
    let under = kids.get(row.item.session_id.as_str()).map_or(&[][..], Vec::as_slice);
    out.push(task::task(app, row, guides, !under.is_empty()));
    let (first, rest) = under.split_at(under.len().min(groups::SUBTASKS_SHOWN));
    let folds = !rest.is_empty();
    let all = state(app).unfolded.contains(&row.item.session_id);
    let shown = if all { under } else { first };
    for (i, kid) in shown.iter().enumerate() {
        guides.push(folds || i + 1 < shown.len());
        draw(app, kid, kids, guides, out);
        guides.pop();
    }
    if folds {
        guides.push(false);
        let working = !all && groups::working(rest, kids);
        out.push(more(app, &row.item.session_id, all, under.len(), working, guides));
        guides.pop();
    }
}

/// "Show all N", or "Show less" once they are: the "Waiting on you" card's
/// button, laid out as the last subtask, with the orb of one `working` out of sight.
fn more(app: &App, id: &str, all: bool, total: usize, working: bool, guides: &[bool]) -> El {
    let label = if all {
        "Show less".into()
    } else {
        format!("Show all {total}")
    };
    let key = format!("{}/subtasks", task::key(id));
    let (id, at) = (id.to_string(), key.clone());
    let button = Button::new(key).label(label);
    let button = if working {
        button.leading(task::working_orb(app))
    } else {
        button
    };
    button
        .variant(Variant::Ghost)
        .size(Size::Xs)
        .muted()
        .build(app.look())
        .w_full()
        .h(task::SUB)
        .justify_start()
        .gap(8.0)
        .pl(indent(guides.len()))
        .children(rails(app, guides, false, task::SUB / 2.0, 0.0))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let unfolded = &mut app.part_mut::<State>().unfolded;
            if !unfolded.remove(&id) {
                unfolded.insert(id.clone());
                return;
            }
            // The rows that go were above it, and would take it out of view.
            tx.scroll_into_view(at.clone());
        })
}

/// A count only where there is more than one row to count.
fn heading(app: &App, label: &'static str, count: usize) -> El {
    let ink = app.look().c.muted_foreground;
    let tally = (count > 1).then(|| text(count.to_string()).font(TNUM).color(fade(ink, 0.4)));
    row()
        .key(format!("group/{label}"))
        .role("heading")
        .label(label)
        .min_h(24.0)
        .items_center()
        .gap(6.0)
        .px(8.0)
        .child(text(label).font(type_::UI).color(fade(ink, 0.7)))
        .children(tally)
}

const TNUM: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..type_::UI
};
