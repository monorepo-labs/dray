//! What the chat holds, over every session it has had: each agent switch
//! starts a new one, and the reader sees one conversation.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ui_base::App;
use ui_base::dray_core::bots::Bot;
use ui_base::store::Load;
use ui_base::turns::Event;
use ui_talk::reader_reactions;

use crate::State;
use crate::items::{Item, Row, drawn_segments, items, rows, starts_time_run, unread_start};

/// The bot whose chat `session` is part of.
pub fn bot_of<'a>(app: &'a App, session: &str) -> Option<&'a Bot> {
    app.store.bot_at(&app.store.session(session)?.cwd)
}

/// The chat's sessions from before `session`, oldest first.
pub fn earlier_ids(app: &App, session: &str) -> Vec<String> {
    let ids = app.store.earlier_chats(session).into_iter();
    ids.map(str::to_string).collect()
}

fn ready(app: &App, id: &str) -> bool {
    app.store.chats.get(id).is_some_and(|c| c.load == Load::Ready)
}

/// The sessions the chat draws, oldest first and `session` last, with none
/// missing between: one still loading, or not read back to its start, would
/// leave a gap the chat could not tell from the conversation. And whether there
/// are more before them.
fn drawn(app: &App, session: &str) -> (Vec<String>, bool) {
    let ids = earlier_ids(app, session);
    let missing = ids.iter().rposition(|id| !ready(app, id));
    let from = missing.map_or(0, |at| at + 1);
    let mut run = ids[from..].to_vec();
    run.push(session.into());
    let unread = |id: &String| app.store.chats.get(id).is_some_and(|c| c.older_before.is_some());
    let drawn = drawn_segments(&run, unread).to_vec();
    let more = drawn.len() <= ids.len();
    (drawn, more)
}

/// Loads the chat's earlier sessions and keeps them for as long as it is on
/// screen. Called before each frame, so it asks only as the list changes: one
/// that can't be read would be asked for on every frame.
pub fn keep_earlier(app: &mut App, session: Option<&str>) {
    let ids = session.map_or_else(Vec::new, |id| earlier_ids(app, id));
    let state = app.part_mut::<State>();
    if state.earlier != ids {
        state.earlier.clone_from(&ids);
        app.chats(|store| store.set_drawn(&ids));
    }
}

/// What came of asking for more of the log.
#[derive(Debug, PartialEq)]
pub enum Further {
    Asked,
    /// There is nothing further back, or it can't be had.
    Done,
}

/// Lets go of the pages read back, so a chat read up and left holds what it
/// opened on again.
pub fn drop_read(app: &mut App, session: &str) {
    let mut ids = earlier_ids(app, session);
    ids.push(session.into());
    app.chats(|store| ids.iter().for_each(|id| store.drop_older(id, None)));
}

/// Where the chat is read back to: the oldest session drawn and the place in
/// its log, or in front of all of it.
pub type Cursor = (String, Option<u64>);

/// Where the next page would be read from. `None` where none can be asked for
/// now: one is on its way, or there is nothing before.
pub fn cursor(app: &App, session: &str) -> Option<Cursor> {
    let (run, more) = drawn(app, session);
    let oldest = run.into_iter().next()?;
    let chat = app.store.chats.get(&oldest)?;
    let before = chat.older_before;
    (!chat.loading_older && (more || before.is_some())).then_some((oldest, before))
}

/// Reads further back than what is held, `turns` at a time where a hunt asks.
pub fn read_further(app: &mut App, session: &str, turns: Option<u32>) -> Further {
    let (run, more) = drawn(app, session);
    let oldest = &run[0];
    if app.store.chats.get(oldest).is_some_and(|c| c.older_before.is_some()) {
        app.chats(|store| store.load_older(oldest, turns));
        return Further::Asked;
    }
    // `keep_earlier` asked for the one before it: it is on its way, or can't be had.
    let ids = earlier_ids(app, session);
    let before = ids.len().checked_sub(run.len()).and_then(|at| ids.get(at));
    if more && before.is_some_and(|id| app.store.reading(id)) {
        Further::Asked
    } else {
        Further::Done
    }
}

/// One line of the chat.
#[derive(Clone, Debug)]
pub enum Line {
    /// Unread replies begin here.
    New,
    /// When what follows was said. With the row it opens, whose key it takes.
    Time { row: String, at: String },
    /// `tight` where a reply stacks on the reply before it.
    Row { key: String, row: Row, tight: bool },
}

impl Line {
    pub fn key(&self) -> String {
        match self {
            Line::New => "new".into(),
            Line::Time { row, .. } => format!("time {row}"),
            Line::Row { key, .. } => key.clone(),
        }
    }
}

/// What the chat was worked out from: each session it draws with its log's
/// version, and where unread replies begin.
pub type Key = (Vec<(String, u64)>, bool, Option<String>);

pub struct Chat {
    pub items: Vec<Item>,
    pub lines: Vec<Line>,
    /// The reader's own reactions, by message.
    pub mine: HashMap<String, String>,
    /// Every event drawn from, for telling a message that is not drawn from one
    /// not yet loaded.
    pub events: Vec<Event>,
    /// Messages exist above the loaded ones.
    pub more: bool,
}

/// Whether a row draws the bot's bubble, which one after it stacks against. A
/// reply to another bot draws its "Replied to" line alone.
pub fn is_bubble(row: &Row) -> bool {
    matches!(row, Row::One(Item::Assistant { replied_to, .. }) if replied_to.is_empty())
}

/// The rows of `items` under their time labels and the NEW divider. "From"
/// rows, a task's messages to the bot, are left out: the bot's reply already
/// says what came in.
///
/// `named` is the key an event's row is drawn under: a prompt keeps the one it
/// was drawn under at the send. `held` are the keys of the rows drawn before.
fn lines(
    items: &[Item],
    new_from: Option<&str>,
    held: &HashSet<String>,
    named: impl Fn(&Event) -> String,
) -> Vec<Line> {
    let shown = items.iter().filter(|i| !matches!(i, Item::Report { .. }));
    let rows = rows(shown.cloned().collect(), held);
    let mut lines = Vec::with_capacity(rows.len());
    let mut before: Option<(String, bool)> = None;
    for row in rows {
        if new_from == Some(row.key()) {
            lines.push(Line::New);
        }
        let event = match &row {
            Row::One(item) => item.event(),
            _ => None,
        };
        let key = event.map_or_else(|| row.key().into(), &named);
        let at = row.time().to_string();
        let timed = starts_time_run(before.as_ref().map(|(at, _)| at.as_str()), &at);
        if timed {
            lines.push(Line::Time {
                row: key.clone(),
                at: at.clone(),
            });
        }
        let bubble = is_bubble(&row);
        let tight = !timed && bubble && before.is_some_and(|(_, bubble)| bubble);
        lines.push(Line::Row { key, row, tight });
        before = Some((at, bubble));
    }
    lines
}

/// The chat as it stands, worked out again only when a log moved.
pub fn chat(app: &App, session: &str) -> Rc<Chat> {
    let (drawn, more) = drawn(app, session);
    let of = |id: &String| app.store.chats.get(id);
    let more = more || of(&drawn[0]).is_some_and(|c| c.older_before.is_some());
    let versions = drawn.iter().map(|id| (id.clone(), of(id).map_or(0, |c| c.version)));
    let state = app.part::<State>().expect("made in init");
    let new_from = state.unread.from(session).map(String::from);
    let key: Key = (versions.collect(), more, new_from);
    let mut built = state.built.borrow_mut();
    if let Some((of, chat)) = &*built
        && *of == key
    {
        return chat.clone();
    }
    let logs = || drawn.iter().filter_map(of);
    let mut commands = state.commands.borrow_mut();
    let items: Vec<Item> = logs().flat_map(|c| items(&c.events, &mut commands)).collect();
    let events: Vec<Event> = logs().flat_map(|c| c.events.iter().cloned()).collect();
    commands.keep(&events);
    let named = |event: &Event| match of(&event.session_id) {
        Some(chat) => chat.row_id(event).to_string(),
        None => event.id.clone(),
    };
    let before = built.iter().flat_map(|(_, chat)| &chat.lines);
    let held: HashSet<String> = before
        .filter_map(|line| match line {
            Line::Row { key, .. } => Some(key.clone()),
            _ => None,
        })
        .collect();
    let chat = Rc::new(Chat {
        lines: lines(&items, key.2.as_deref(), &held, named),
        mine: reader_reactions(&events),
        items,
        events,
        more,
    });
    *built = Some((key, chat.clone()));
    chat
}

/// Where unread replies begin, read as the chat opens and settled once the
/// messages above say: opening it clears its mark, and the divider has to stay
/// where it was.
#[derive(Default)]
pub struct Unread {
    /// The chat that had unread replies when it was opened.
    of: Option<String>,
    /// The last thing in it then. `None` until it is loaded.
    up_to: Option<Option<String>>,
    from: Option<Option<String>>,
}

impl Unread {
    pub fn opened(of: Option<String>) -> Unread {
        Unread {
            of,
            ..Unread::default()
        }
    }

    fn from(&self, session: &str) -> Option<&str> {
        let of = self.of.as_deref() == Some(session);
        self.from.as_ref()?.as_deref().filter(|_| of)
    }
}

/// Settles where unread replies begin. True where that is now.
pub fn settle_unread(app: &mut App, session: &str) -> bool {
    let state = app.part_mut::<State>();
    if state.unread.of.as_deref().is_some_and(|of| of != session) {
        state.unread = Unread::default();
    }
    if state.unread.of.is_none() || state.unread.from.is_some() || !ready(app, session) {
        return false;
    }
    let chat = chat(app, session);
    let unread = &mut app.part_mut::<State>().unread;
    let last = || chat.items.last().map(|i| i.key().to_string());
    let up_to = unread.up_to.get_or_insert_with(last);
    unread.from = unread_start(&chat.items, up_to.as_deref(), !chat.more);
    unread.from.is_some()
}

/// A task as the chat names it, by its whole id or the start of one.
pub fn task_of(app: &App, id: &str) -> Option<(String, String)> {
    let is = |held: &str| held == id || (id.len() >= 8 && held.starts_with(id));
    let mut all = app.store.sessions.iter();
    all.find(|s| is(&s.session_id))
        .map(|s| (s.session_id.clone(), s.title.clone()))
}

#[cfg(test)]
#[path = "chat_tests.rs"]
mod tests;
