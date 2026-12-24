//! Every task a bot handed out, at any depth, grouped by what the reader can
//! do about each. They run hidden from the sidebar, so this is where they are
//! found and handled.

use std::collections::HashMap;

use rune::{El, ScrollSpec, TextStyle, col, el, row, text};
use ui_base::{App, Place, fade, type_};

use crate::{crew, groups, menu, pr_of, row as task};
use ui_base::store::crew::CrewRow;

/// `--panel-foot`: the room a bot's pane keeps for the band its views switch on.
const FOOT: f32 = 30.0;

pub fn panel(app: &App, id: &str) -> El {
    let look = app.look();
    let rows = crew(app, id);
    let scroller = col()
        .key(format!("tasks/{id}"))
        .scroll(ScrollSpec::default())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(FOOT);
    let under = app.draw(Place::BotRuns(id));
    if rows.is_empty() {
        let note = text("Nothing handed off yet. Work this bot starts shows up here.")
            .font(type_::UI)
            .color(look.c.muted_foreground)
            .wrap();
        let note = row().w_full().px(12.0).py(24.0).child(note.shrink());
        return scroller.child(note).children(under);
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
    scroller.child(list).children(under)
}

/// A task, then its subtasks wherever it files, one step in. `guides` says, per
/// level above, whether that line carries on below.
fn draw<'a>(
    app: &App,
    row: &CrewRow<'a>,
    kids: &HashMap<&'a str, Vec<&CrewRow<'a>>>,
    guides: &mut Vec<bool>,
    out: &mut Vec<El>,
) {
    let under = kids.get(row.item.session_id.as_str()).map_or(&[][..], Vec::as_slice);
    out.push(task::task(app, row, guides, !under.is_empty()));
    for (i, kid) in under.iter().enumerate() {
        guides.push(i + 1 < under.len());
        draw(app, kid, kids, guides, out);
        guides.pop();
    }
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
