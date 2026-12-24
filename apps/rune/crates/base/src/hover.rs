//! Reads a task's transcript while the pointer rests on something that opens
//! it, so the click finds it there (`hooks/useHoverPrefetch.ts`).

use std::time::Duration;

use rune::{El, PointerEvent, Tx};

use crate::App;

/// Long enough that sweeping down a list reads nothing.
const REST: Duration = Duration::from_millis(100);
/// How long a read outlives the pointer once the element was pressed. Opening a
/// task can wait on a lookup before it asks for the transcript, and the row may
/// leave the screen meanwhile.
const PRESSED: Duration = Duration::from_secs(3);

/// ⌘ held, or Ctrl off a Mac, as a click reads it (`isModClick`).
pub(crate) fn is_mod(held: rune::Mods) -> bool {
    held.cmd || held.logo || (cfg!(not(target_os = "macos")) && held.ctrl)
}

/// What the pointer is on.
#[derive(Default)]
pub(crate) struct Hover {
    over: Option<Over>,
    waits: u64,
}

struct Over {
    session: String,
    with_mod: bool,
    pressed: bool,
    /// The wait that is running, so one called off starts nothing.
    waiting: Option<u64>,
    asked: bool,
    ticket: Option<u64>,
}

/// Has `row` read `session`'s transcript once the pointer rests on it. With
/// `with_mod`, ⌘ (Ctrl off a Mac) must be held too, for a row whose plain click
/// does something else. Uses the row's own hover, move and pressing handlers.
pub fn prefetches(row: El, session: &str, with_mod: bool) -> El {
    let (enter, moved, down) = (session.to_string(), session.to_string(), session.to_string());
    let row = row
        .on_hover_change(move |app: &mut App, inside, tx: &mut Tx| match inside {
            true => app.hover_in(&enter, with_mod, is_mod(tx.mods())),
            false => app.hover_out(&enter),
        })
        .on_pressing_change(move |app: &mut App, pressing, _: &mut Tx| {
            if let Some(over) = app.hover.over.as_mut().filter(|o| pressing && o.session == down) {
                over.pressed = true;
            }
        });
    if !with_mod {
        return row;
    }
    // ⌘ pressed while the window was not focused is told to nobody, but the
    // next move of the pointer still carries it.
    row.on_pointer_move_local(move |app: &mut App, _: PointerEvent, tx: &mut Tx| {
        if app.hover.over.as_ref().is_some_and(|o| o.session == moved) {
            app.hover_mods(is_mod(tx.mods()));
        }
    })
}

impl App {
    /// [`prefetches`] for an element with a hover handler of its own: says that
    /// the pointer came onto it, or left.
    pub fn hovers(&mut self, session: &str, inside: bool) {
        match inside {
            true => self.hover_in(session, false, false),
            false => self.hover_out(session),
        }
    }

    fn hover_in(&mut self, session: &str, with_mod: bool, held: bool) {
        self.leave();
        self.hover.over = Some(Over {
            session: session.into(),
            with_mod,
            pressed: false,
            waiting: None,
            asked: false,
            ticket: None,
        });
        if !with_mod || held {
            self.rest();
        }
    }

    /// Moving straight from one row to the next can say so in either order.
    fn hover_out(&mut self, session: &str) {
        if self.hover.over.as_ref().is_some_and(|o| o.session == session) {
            self.leave();
        }
    }

    fn leave(&mut self) {
        let Some(over) = self.hover.over.take() else { return };
        let Some(ticket) = over.ticket else { return };
        let drop = move |app: &mut App| app.chats(|store| store.unhover(&over.session, ticket));
        match over.pressed {
            true => self.later(PRESSED, drop),
            false => drop(self),
        }
    }

    fn rest(&mut self) {
        let Some(over) = &mut self.hover.over else { return };
        if over.asked || over.waiting.is_some() {
            return;
        }
        self.hover.waits += 1;
        let this = self.hover.waits;
        over.waiting = Some(this);
        self.later(REST, move |app| {
            let Some(over) = app.hover.over.as_mut().filter(|o| o.waiting == Some(this)) else {
                return;
            };
            (over.waiting, over.asked) = (None, true);
            let session = over.session.clone();
            let ticket = app.chats(|store| store.hover(&session));
            if let Some(over) = &mut app.hover.over {
                over.ticket = ticket;
            }
        });
    }

    /// Letting go before the read starts stops it starting. Once started, only
    /// leaving drops it.
    pub(crate) fn hover_mods(&mut self, held: bool) {
        match &mut self.hover.over {
            Some(over) if over.with_mod && held => self.rest(),
            Some(over) if over.with_mod => over.waiting = None,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
