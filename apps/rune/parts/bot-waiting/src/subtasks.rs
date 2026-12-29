//! A task's unsettled subtasks, over its composer (`components/chat/Subtasks.tsx`):
//! the "Waiting on you" card's shape, so a task idle on its own subtask reads as
//! waiting rather than stuck.

use rune::{Anim, Cursor, El, Tx, col, row, text};
use ui_base::faces::{Orb, OrbState};
use ui_base::kit;
use ui_base::store::one_line;
use ui_base::{Action, App, is_mod, prefetches, radius, shell, type_};

use crate::card::{ROWS_SHOWN, card, count, more, soft, swept};
use crate::watch::{crew_of, state, state_mut};

#[derive(Default)]
pub struct Subtasks {
    /// The task these are under.
    of: Option<String>,
    rows: Vec<Subtask>,
    all: bool,
}

struct Subtask {
    id: String,
    title: String,
    working: bool,
}

/// Works them out for the task on screen. A bot's chat has none: its Tasks tab
/// lists them.
pub fn follow(app: &mut App) {
    let of = app.nav.session.clone();
    let task = of.as_deref().and_then(|id| app.store.session(id));
    let task = task.filter(|i| app.store.bot_at(&i.cwd).is_none());
    let crew = task.map_or_else(Vec::new, |i| crew_of(app, &i.session_id, &[]));
    let own = crew.iter().filter(|r| r.parent.is_none());
    let rows = own
        .map(|r| Subtask {
            id: r.item.session_id.clone(),
            title: one_line(&r.item.title),
            working: r.busy && !r.asking,
        })
        .collect();
    let held = &mut state_mut(app).subtasks;
    let all = held.all && held.of == of;
    *held = Subtasks { of, rows, all };
}

/// Never beside a split, which is several conversations side by side already.
pub fn draw(app: &App, id: &str) -> Option<El> {
    let look = app.look();
    let held = &state(app).subtasks;
    if held.of.as_deref() != Some(id) || held.rows.is_empty() || app.nav.group.is_some() {
        return None;
    }
    let total = held.rows.len();
    let capped = !held.all && total > ROWS_SHOWN;
    let head = row()
        .w_full()
        .h(24.0)
        .items_center()
        .pl(8.0)
        .child(
            text("Subtasks")
                .font(type_::UI)
                .color(look.c.muted_foreground)
                .selectable(true),
        )
        .children(count(look, total));
    let rows = held.rows.iter().take(if capped { ROWS_SHOWN } else { total });
    let more = (total > ROWS_SHOWN).then(|| {
        more(look, "subtasks/more", capped, total, |app: &mut App, _: &mut Tx| {
            let held = &mut state_mut(app).subtasks;
            held.all = !held.all;
        })
    });
    let card = card(look, "subtasks")
        .child(head)
        .children(rows.map(|task| subtask(app, task)))
        .children(more);
    Some(
        row()
            .w_full()
            .justify_center()
            .mb(8.0)
            .child(col().w_full().max_w(shell::COLUMN).px(12.0).child(card)),
    )
}

fn subtask(app: &App, task: &Subtask) -> El {
    let look = app.look();
    let orb = match task.working {
        true => Orb::new(OrbState::Working).label("Working"),
        false => Orb::new(OrbState::Blink).ink(look.c.muted_foreground),
    };
    let id = task.id.clone();
    let line = row()
        .key(format!("subtask/{id}"))
        .role("button")
        .label(task.title.clone())
        .w_full()
        .items_center()
        .gap(10.0)
        .px(8.0)
        .py(6.0)
        .radius(radius::LG)
        .cursor(Cursor::Pointer)
        .click_slop(kit::STRAY)
        .hover_fill(soft(look))
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .focus_ring(2.0, 0.0, look.c.ring)
        .child(row().size(24.0, 24.0).center().child(orb.size(24.0).el(look)))
        .child(
            swept(text(task.title.clone()))
                .font(type_::UI)
                .color(look.c.foreground)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let id = id.clone();
            // ⌘-click goes to it rather than opening its tab.
            let alone = is_mod(tx.mods());
            app.act(Action::OpenTask { id, alone }, tx);
        });
    prefetches(line, &task.id, false)
}

#[cfg(test)]
#[path = "subtasks_tests.rs"]
mod tests;
