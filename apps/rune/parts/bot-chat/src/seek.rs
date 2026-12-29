//! Finds a message further back and shows it: the one a quote answers, or the
//! bot's reply to a task's last report. One above what is loaded is read back
//! to, a page at a time.

use std::collections::HashSet;
use std::ops::Range;
use std::time::Duration;

use rune::Tx;
use ui_base::{Action, App};

use crate::State;
use crate::chat::{Chat, Cursor, Further, Line, chat, cursor, read_further};
use crate::items::{Item, Row, task_context};
use crate::run;
use crate::scroll;
use crate::view::row_key;

/// Turns a page while it hunts. Each lands as one redraw of the chat, which
/// costs more than the read, so a long way back is taken in few of them.
const PAGE: u32 = 64;

/// The gap left above a reply jumped to, so it isn't flush against the header.
const JUMP_PAD: f32 = 12.0;

/// How long the reply to a task stays lit, and how long that takes to come and go.
const LIT: Duration = Duration::from_millis(1600);
pub const FADE: f32 = 0.7;

/// How far the lit band reaches past its rows, across and at its ends.
pub const BAND: [f32; 2] = [12.0, 8.0];

#[derive(Clone, Debug, PartialEq)]
pub enum For {
    /// A message, by its event.
    Message(String),
    /// The bot's reply to this task's last report.
    Task(String),
}

#[derive(Default)]
pub struct Seek {
    /// The session it hunts in, what for, and where it last read back from.
    hunt: Option<(String, For, Option<Cursor>)>,
    /// The task whose reply is lit, and whether that is on its way out.
    pub band: Option<(String, bool)>,
    turn: u64,
}

impl Seek {
    pub fn hunting(&self) -> bool {
        self.hunt.is_some()
    }
}

pub fn start(app: &mut App, session: &str, what: For, tx: &mut Tx) {
    let seek = &mut app.part_mut::<State>().seek;
    seek.hunt = Some((session.into(), what, None));
    go_on(app, session, tx);
}

/// Gives the hunt up, as its chat leaves the screen: what it found would move
/// the reader, or open a task, somewhere they are no longer looking.
pub fn stop(app: &mut App) {
    app.part_mut::<State>().seek.hunt = None;
}

/// The lines a task's reply stands in, the labels over it included.
pub fn context(chat: &Chat, task: &str) -> Option<Range<usize>> {
    let keys: HashSet<String> = task_context(&chat.items, task);
    let has = |line: &Line| match line {
        Line::Row { row, .. } => row.items().iter().any(|i| keys.contains(i.key())),
        _ => false,
    };
    let first = chat.lines.iter().position(has)?;
    let last = chat.lines.iter().rposition(has)?;
    let labels = chat.lines[..first].iter().rev();
    let labels = labels.take_while(|l| !matches!(l, Line::Row { .. })).count();
    Some(first - labels..last + 1)
}

/// The line that draws `event`.
fn drawn<'a>(chat: &'a Chat, event: &str) -> Option<&'a Line> {
    let is = |item: &Item| {
        let message = match item {
            // One to another bot draws a line in place of its words.
            Item::Assistant { replied_to, .. } => replied_to.is_empty(),
            _ => matches!(item, Item::User { .. } | Item::BotMessage { .. }),
        };
        message && item.key() == event
    };
    let shows = |line: &&Line| matches!(line, Line::Row { row: Row::One(item), .. } if is(item));
    chat.lines.iter().find(shows)
}

/// Takes the hunt a step on, if there is one. True where the screen changed.
pub fn go_on(app: &mut App, session: &str, tx: &mut Tx) -> bool {
    let seek = &mut app.part_mut::<State>().seek;
    let Some((of, what, asked)) = seek.hunt.clone() else {
        return false;
    };
    if of != session {
        seek.hunt = None;
        return false;
    }
    let chat = chat(app, session);
    match &what {
        For::Message(event) => {
            if let Some(line) = drawn(&chat, event) {
                let key = row_key(app, line);
                app.part_mut::<State>().seek.hunt = None;
                scroll::leave_end(app, session, tx);
                tx.scroll_center_in(scroll::key(session), key);
                ui_talk::light(app, event);
                return true;
            }
            // Loaded, but drawn by nothing: reading further back would not help.
            if chat.events.iter().any(|e| e.id == *event) {
                app.part_mut::<State>().seek.hunt = None;
                return false;
            }
        }
        For::Task(task) => {
            if let Some(lines) = context(&chat, task) {
                app.part_mut::<State>().seek.hunt = None;
                scroll::leave_end(app, session, tx);
                open_runs(app, &chat.lines[lines.clone()]);
                let gap = if lines.start == 0 { 0.0 } else { crate::view::GAP };
                tx.scroll_key_to(row_key(app, &chat.lines[lines.start]), JUMP_PAD + BAND[1] - gap);
                light(app, task);
                return true;
            }
        }
    }
    let at = cursor(app, session);
    // The page is on its way, or the store asks for it again itself.
    if at == asked && at.as_ref().is_some_and(|(_, before)| before.is_some()) {
        return false;
    }
    if chat.more && (at.is_none() || read_further(app, session, Some(PAGE)) == Further::Asked) {
        scroll::reads(app, session);
        if let Some((_, _, asked)) = &mut app.part_mut::<State>().seek.hunt {
            *asked = at;
        }
        return false;
    }
    app.part_mut::<State>().seek.hunt = None;
    if let For::Task(id) = what {
        app.act(Action::OpenTask { id, alone: false }, tx);
    }
    true
}

/// Opens what is folded among `lines`, so what was jumped to is on screen.
fn open_runs(app: &mut App, lines: &[Line]) {
    for line in lines {
        if let Line::Row {
            row: Row::Learned { key, .. } | Row::Started { key, .. },
            ..
        } = line
        {
            run::set_open(app, key, true);
        }
    }
}

fn light(app: &mut App, task: &str) {
    let seek = &mut app.part_mut::<State>().seek;
    seek.band = Some((task.into(), false));
    seek.turn += 1;
    let turn = seek.turn;
    app.after(LIT, move |app, _| {
        let seek = &mut app.part_mut::<State>().seek;
        if let Some((_, going)) = seek.band.as_mut().filter(|_| seek.turn == turn) {
            *going = true;
        }
    });
    app.after(LIT + Duration::from_secs_f32(FADE), move |app, _| {
        let seek = &mut app.part_mut::<State>().seek;
        if seek.turn == turn {
            seek.band = None;
        }
    });
}

#[cfg(test)]
#[path = "seek_tests.rs"]
mod tests;
