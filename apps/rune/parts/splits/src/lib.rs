//! Two chats side by side, dropping one on another, the grid; and a tab dragged
//! out of the row into a card beside the main one (`SplitView.tsx`,
//! `SplitPanes.tsx`, and what `App.tsx` wires them to).
//!
//! What a split is, and both drags that make one, are `ui-splits`, which the
//! sidebar and the tab row read as well.

mod cards;
mod grid;
mod keys;
#[cfg(test)]
mod tests;
mod zone;

use std::cell::Cell;

use rune::{Anim, El, KeyEvent, Mods, Transition, Tx, row};
use ui_base::{Action, App, CHAT_MIN, DigitRow, Page, Part, Place, Value, View};
use ui_splits::{groups, panes, session};

pub struct Splits;

#[derive(Default)]
struct State {
    /// The accelerator is down, so each pane shows the key that reaches it.
    held: bool,
    /// Whose composer holds words. The other panes give way while it is the focused one's.
    typed: Option<String>,
    /// Drawing a chat for a pane, which is the transcript's to answer.
    inside: Cell<bool>,
    /// The panes last said to be on screen.
    seen: Vec<String>,
    /// The version of the list the groups were last checked against.
    list: Option<u64>,
    /// Where each card was last drawn, and the width each had as a gap was taken.
    cards: cards::Rects,
    gap: Option<cards::Pull>,
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// Whole as it mounts and moved at once, where Rune would fade and spring it.
fn still(e: El) -> El {
    e.transition(Transition::none()).frame_motion(Anim::INSTANT)
}

/// Takes what width is left, its own content at the end of it (`ml-auto`).
fn trailing(e: El) -> El {
    row().grow(1.0).justify_end().child(e.shrink_by(0.0))
}

/// The chat itself, for a pane or a card of it.
fn chat(app: &App, session: &str) -> Option<El> {
    let inside = &state(app).inside;
    let was = inside.replace(true);
    let chat = app.draw(Place::View(View::Chat, session));
    inside.set(was);
    chat
}

/// The session whose tabs the titlebar draws: a bot's chat over its lit task.
fn row_of(app: &App) -> Option<&str> {
    let shown = app.nav.session.as_deref().filter(|_| app.nav.main() == Page::Task)?;
    Some(app.nav.row.as_deref().unwrap_or(shown))
}

/// Everything beside the open task: the grid's panes, and the tasks in split cards.
fn on_screen(app: &App) -> Vec<String> {
    let grid = groups::active(app);
    let mut ids: Vec<String> = grid.iter().flat_map(|g| g.members()).map(Into::into).collect();
    let held = row_of(app).zip(ui_splits::of(app));
    let cards = held.map(|(row, splits)| splits.panes.split_panes(row));
    ids.extend(
        cards
            .into_iter()
            .flatten()
            .filter_map(|k| k.strip_prefix("task:").map(Into::into)),
    );
    ids
}

impl Part for Splits {
    fn id(&self) -> &'static str {
        "splits"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
        app.part_mut::<ui_splits::Splits>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::View(View::Chat, id) if !state(app).inside.get() => match groups::active(app) {
                Some(grid) if grid.holds(id) => Some(grid::grid(app, &grid, id)),
                _ => zone::single(app, id, chat(app, id)?),
            },
            Place::Over(Page::NewTask) => Some(zone::empty(app)),
            Place::SplitCards(_, left) => cards::beside(app, row_of(app)?, left),
            Place::Overlay => zone::overlay(app),
            _ => None,
        }
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::ClosePane(session, key) => {
                let row = cards::row_of_page(app, session);
                tx.instant();
                row.is_some_and(|row| app.part_mut::<ui_splits::Splits>().panes.remove(&row, key))
            }
            Action::Open(id) => session::swallows(app, id),
            // Heard on its way to whoever wants it.
            Action::Typed(typing) => {
                let state = app.part_mut::<State>();
                if !typing.text.is_empty() {
                    state.typed = typing.session.clone();
                } else if state.typed == typing.session {
                    state.typed = None;
                }
                false
            }
            _ => false,
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        keys::key(key, app, tx)
    }

    fn digit(&self, row: DigitRow, slot: usize, app: &mut App, tx: &mut Tx) -> bool {
        row == DigitRow::PaneFocus && keys::focus(slot, app, tx)
    }

    fn modifiers(&self, held: Mods, app: &mut App) {
        app.part_mut::<State>().held = held.cmd;
        ui_splits::tab::hold(app, held.alt);
    }

    fn connected(&self, app: &mut App) {
        // Read again, for a pane whose transcript never came.
        app.part_mut::<State>().seen.clear();
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        if let Some(id) = payload["sessionId"].as_str().filter(|_| name == "session_deleted") {
            app.part_mut::<ui_splits::Splits>().panes.forget(id);
        }
    }

    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        let mut moved = false;
        app.part_mut::<ui_splits::Splits>().dropped = None;
        if app.store.listed && state(app).list != Some(app.store.list_version) {
            app.part_mut::<State>().list = Some(app.store.list_version);
            moved |= groups::tidy(app);
        }
        let grid = groups::active(app);
        let group = grid.map(|g| format!("group:{}", g.id));
        // One conversation keeps a readable floor whatever the panes beside it
        // are dragged to; a grid holds several small ones on purpose.
        let floor = if group.is_some() { 0.0 } else { CHAT_MIN };
        let share = row_of(app).map_or((1.0, 0.0), |row| {
            let splits = &app.part::<ui_splits::Splits>().expect("made in init").panes;
            splits.lit_group(row).map_or((1.0, 0.0), |lit| {
                (splits.weight(row, &lit.lead), panes::own_min(&lit.lead))
            })
        });
        let next = (group, floor, share);
        let was = (app.nav.group.clone(), app.panes.chat_floor, app.panes.share);
        if next != was {
            (app.nav.group, app.panes.chat_floor, app.panes.share) = next;
            moved = true;
        }
        let seen = on_screen(app);
        if state(app).seen != seen {
            app.part_mut::<State>().seen.clone_from(&seen);
            app.chats(|store| store.set_panes(&seen));
            seen.iter().for_each(|id| app.prefetch(id));
            moved = true;
        }
        moved
    }
}
