//! The chat: what was asked, what was said, and what is being said now
//! (`components/chat/Transcript.tsx`, `TurnBlock.tsx`).
//!
//! `rows` decides which lines there are, `live` is the window over a running
//! turn, `said` the reader's own words and `note` everything else. Tool calls
//! are the `tools` part's, cards the `cards` part's.
//! `scroll` keeps the reader's place, `jump` goes to what a reply answers, and `skeleton` stands in for a chat whose
//! server is away.

mod body;
mod guess;
mod jump;
mod live;
mod note;
#[cfg(test)]
mod picture_tests;
#[cfg(test)]
mod prompt_tests;
mod rows;
mod said;
mod scroll;
mod skeleton;

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Weak;
use std::time::Duration;

use rune::growth::edge::NO_MASK;
use rune::{El, GrowthSpec, Key, KeyEvent, ScrollSpec, Spring, Transition, Tx, WheelEvent, col, row, text};
use serde_json::Value;
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P, BlockType, ReplyRef};
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::store::SessionStatus;
use ui_base::store::{Chat, Link, Load, is_provisional};
use ui_base::{App, Page, PanelTab, Part, Place, QUESTION_FORM, Shortcut, View, kit, pressed, shell::COLUMN, type_};
use ui_issues::Issues;
use ui_markdown::Reading;
use ui_pictures::{Media, Picture, Root, media_row, watch_scroller};
use ui_turns::media::segment_media;
use ui_turns::{Event, Item, Transcript as Turns, Turn, secret_card, tools};

use rows::{GAP, LIVE_ROWS, Line, Row, TURN_GAP, fold_key, live_key};

pub struct Transcript;

/// What the reader opened, and what was measured or counted along the way.
#[derive(Default)]
struct State {
    /// The visit the folds are of. Left and come back to, a chat starts folded.
    visit: u64,
    /// Folds by turn and stretch, open or shut.
    folds: HashMap<String, bool>,
    folded: u64,
    /// Thoughts and long prompts shown whole, by event.
    opened: HashSet<String>,
    scroll: scroll::Scrolls,
    landing: ui_talk::Landing,
    jump: Option<jump::Jump>,
    cards: Cards,
    /// The transcript [`hold_cards`] and [`count_waits`] last saw.
    counted: std::rc::Weak<Turns>,
    heights: HashMap<String, f32>,
    /// By chat, the message landing in a running turn's window.
    landed: HashMap<String, live::Landed>,
    slides: HashMap<String, live::Slide>,
    /// By chat, what goes on being drawn while a reader's scroll in a turn's work comes to rest:
    /// that turn's work has folded since.
    still: HashMap<String, Rc<Turns>>,
    waits: HashMap<String, Wait>,
    lines: RefCell<Option<Lines>>,
    /// What each fold on screen hides, for the transcript it was read in.
    media: RefCell<Lifted>,
    /// The pictures sent with each prompt that carries its own.
    pictures: RefCell<HashMap<String, Sent>>,
    /// What waits on each chat's turn, for the version of the chat it was read in.
    queued: RefCell<HashMap<String, Waiting>>,
}

/// How long an answered card holds its place. The next one is an event of its
/// own, so taking this one away at once drops the chat a card's height and lifts
/// it straight back.
const CARD_EXIT: Duration = Duration::from_millis(500);

/// The cards last open in the chat on screen, and which exit is under way.
#[derive(Default)]
struct Cards {
    of: Option<(String, Rc<Turns>)>,
    leaving: bool,
    exits: u64,
}

/// The list last worked out, for the transcript and the folds it came from.
type Lines = (Rc<Turns>, u64, Rc<Vec<Line>>);

type Lifted = (Option<Rc<Turns>>, HashMap<String, Vec<Media>>);

type Sent = (Weak<AgentEvent>, Rc<[Picture]>);

type Waiting = (u64, Rc<[said::Queued]>);

/// The working line of one chat: whether it was up when last looked at, and how
/// many came before it, which picks its word.
#[derive(Clone, Copy, Default)]
struct Wait {
    up: bool,
    before: u64,
}

impl State {
    fn fold(&mut self, key: &str, open: bool) {
        self.folds.insert(key.into(), open);
        self.folded += 1;
    }

    fn toggle(&mut self, id: &str) {
        if !self.opened.remove(id) {
            self.opened.insert(id.into());
        }
    }
}

impl Part for Transcript {
    fn id(&self) -> &'static str {
        "transcript"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
        app.part_mut::<Issues>();
    }

    fn moved(&self, app: &mut App, _: &mut Tx) {
        let visit = app.nav.visit;
        let state = app.part_mut::<State>();
        if std::mem::replace(&mut state.visit, visit) != visit {
            state.folds.clear();
            state.opened.clear();
            state.folded += 1;
            ui_markdown::fold_all(app);
        }
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::View(View::Chat, id) => Some(chat(app, id)),
            // One of a run's own, in its transcript.
            Place::Work(session, _, Item::Event(event)) => words(app, session, event),
            _ => None,
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        if (app.nav.page, app.nav.view) != (Page::Task, View::Chat) {
            return false;
        }
        let Some(id) = app.nav.session.clone() else {
            return false;
        };
        if pressed(app, Shortcut::ChatBottom, key, tx) {
            scroll::to_end(app, &id, tx);
            return true;
        }
        if ui_base::scroll_chat(&id, key, tx) {
            return true;
        }
        // The chord is the button's: where there is none, it is somebody else's.
        if !pressed(app, Shortcut::QueueSend, key, tx)
            || !said::sends_now(app, &id)
            || said::queued(app, &id).is_empty()
        {
            return false;
        }
        // These answer to ⌘⏎ themselves, and the queue goes after, as in React:
        // stopping the turn first would take the question away. No other field may
        // have it: Rune sends a one-line one on any Return.
        let comment = tx.text_focused() && tx.focused().is_some_and(|on| on.starts_with("comment/"));
        let theirs = key.key == Key::Enter
            && (key.mods.cmd || key.mods.ctrl)
            && (comment || tx.focus_within(QUESTION_FORM) || kit::in_dialog(tx));
        match app.handle().filter(|_| theirs) {
            Some(handle) => handle.update(move |app, _| said::send_now(app, &id)),
            None => said::send_now(app, &id),
        }
        !theirs
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        if name == "agent_event" {
            land(app, payload, tx);
            stay(app, payload, tx);
        }
        if name == "agent_event" && payload["payload"]["type"] == "user_message" {
            keep_pictures(app, payload);
        }
        hold_cards(app);
        count_waits(app);
    }

    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        let landing = app.part_mut::<State>().land_on(tx) | come_to_rest(app, tx);
        let Some(id) = app.nav.session.clone() else {
            return landing;
        };
        // One opened, not only one an event moved.
        if let Some(turns) = app.transcript(&id)
            && Rc::as_ptr(&turns) != app.part_mut::<State>().counted.as_ptr()
        {
            app.part_mut::<State>().counted = Rc::downgrade(&turns);
            hold_cards(app);
            count_waits(app);
        }
        let events = app.store.chats.get(&id).map(|c| c.events.iter());
        let sent = events.and_then(|mut e| e.rfind(|e| is_provisional(e)).map(|e| e.id.clone()));
        if let Some(sent) = sent {
            scroll::sent(app, &id, sent, tx);
        }
        jump::go_on(app, &id, tx) || landing
    }
}

/// Has a reply the reader is in stay where it is as it lands.
fn land(app: &mut App, event: &Value, tx: &Tx) {
    let now = app.now;
    let chat = event["sessionId"].as_str().and_then(|id| app.store.chats.get(id));
    let streaming = chat.and_then(|c| c.streaming.clone());
    let state = app.part_mut::<State>();
    let State {
        landing, scroll, still, ..
    } = state;
    let reading = |id: &str, row: &str| scroll.shows(id, row);
    // One going back to its window would move it, which is not put right till the scroll rests.
    let moving = |id: &str| still.contains_key(id) || scroll.moving(id, tx.clock()).is_some();
    let heard = landing.heard(event, streaming.as_ref(), now, reading, moving, tx);
    state.folded += u64::from(heard.moved);
    if let Some((name, id)) = heard.landed {
        let session = event["sessionId"].as_str().unwrap_or_default();
        // Its height as it was written, so that it need not be laid out once to be known.
        if let Some(height) = state.heights.remove(&name) {
            let up = state.scroll.of(session).is_some_and(|s| s.up);
            if !up {
                state.landed.insert(session.into(), live::Landed::new(id.clone()));
            }
            if !up || state.landing.name(&id).is_some() {
                state.heights.insert(id.clone(), height);
            }
        }
        app.part_mut::<Reading>().renamed(&name, &id);
    }
}

/// Keeps a reader up in the work of a turn, where the window over it just went, on what they had
/// before them, or puts what follows there where none of it is drawn. What else goes from over
/// them, the list makes up for itself.
///
/// Rune ends a scroll under way to put a row that is drawn elsewhere now, so till the reader's
/// comes to rest the turn is drawn as it was.
fn stay(app: &mut App, event: &Value, tx: &mut Tx) {
    let id = event["sessionId"].as_str().unwrap_or_default();
    if event["payload"]["type"] == "delta" || !app.store.on_screen(id) {
        return;
    }
    let state = app.part::<State>().expect("made in init");
    let now = tx.clock();
    let window = state.scroll.window(id, now);
    let Some(window) = window.filter(|_| !state.still.contains_key(id)) else {
        return;
    };
    let Some(turns) = app.transcript(id) else { return };
    let goes_on = drawn(state, &turns, &lines(app, &turns), window);
    let moving = state.scroll.moving(id, now);
    let state = app.part_mut::<State>();
    if goes_on {
        state.scroll.went_on(id, &turns);
    } else if let Some(turns) = moving {
        state.still.insert(id.into(), turns);
        tx.wake_after(REST);
    } else {
        place(app, id, tx);
    }
}

/// Whether the window `window` is one of `lines`.
fn drawn(state: &State, turns: &Turns, lines: &[Line], window: &str) -> bool {
    let mut live = lines.iter().filter(|l| matches!(l.row, Row::Live { .. }));
    live.any(|l| key(state, turns, &l.row).strip_suffix("/live") == Some(window))
}

/// How often a chat that waits for the reader's scroll to come to rest looks whether it has.
const REST: Duration = Duration::from_millis(16);

/// Before each frame: draws the chats whose reader's scroll came to rest as they are now. True
/// where one did.
fn come_to_rest(app: &mut App, tx: &mut Tx) -> bool {
    let state = app.part_mut::<State>();
    let now = tx.clock();
    let moves = |id: &str| state.scroll.window(id, now).is_some() && state.scroll.moving(id, now).is_some();
    let rested: Vec<String> = state.still.keys().filter(|id| !moves(id)).cloned().collect();
    if rested.len() < state.still.len() {
        tx.wake_after(REST);
    }
    for id in &rested {
        app.part_mut::<State>().still.remove(id);
        place(app, id, tx);
    }
    app.part_mut::<State>().scroll.forget_rested(now);
    !rested.is_empty()
}

/// Puts what the reader had before them in work that folded back there.
fn place(app: &App, id: &str, tx: &mut Tx) {
    let state = app.part::<State>().expect("made in init");
    let Some(window) = state.scroll.window(id, tx.clock()) else {
        return;
    };
    let Some(turns) = app.transcript(id) else { return };
    let lines = lines(app, &turns);
    if drawn(state, &turns, &lines, window) {
        return;
    }
    let name = |row: &Row| key(state, &turns, row);
    // One that went on under a message is of the same stretch.
    let stretch = window.split("/from/").next().unwrap_or(window);
    let within = |t: &Turn| stretch.strip_prefix(&*t.key).is_some_and(|rest| rest.starts_with('/'));
    let Some(turn) = turns.turns.iter().rposition(within) else {
        return;
    };
    let of = &turns.turns[turn];
    let [_, height] = state.scroll.pane(id);
    let stood = |item: &str| state.stood(id, window, item).filter(|y| *y < height);
    let apart = |l: &Line| {
        let row = name(&l.row);
        let y = state.scroll.stood(id, &row)?;
        Some((row, y))
    };
    let seen = lines
        .iter()
        .filter(|l| l.row.turn() == turn && !matches!(l.row, Row::Prompt(_) | Row::Fold { .. }))
        .find_map(|l| {
            apart(l).or_else(|| match &l.row {
                Row::Work(_, i) => Some((name(&l.row), stood(of.work[*i].key())? - l.gap)),
                Row::Final(_) => Some((name(&l.row), stood(&jump::last_said(of)?.id)? - l.gap)),
                Row::Live { items, .. } => {
                    let rows: Vec<&Item> = of.work[items.clone()].iter().filter(|i| i.draws()).collect();
                    let shown = &rows[rows.len().saturating_sub(LIVE_ROWS)..];
                    let (row, y) = shown.iter().find_map(|i| Some((i.key(), stood(i.key())?)))?;
                    Some((row.to_string(), y + state.offset(&rows)))
                }
                _ => None,
            })
        });
    let next = || {
        let is = |row: &Row| matches!(row, Row::Fold { turn: t, stretch: s, .. } if *t == turn && fold_key(of, *s) == stretch);
        let at = lines.iter().position(|l| is(&l.row))?;
        let line = lines.get(at + 1)?;
        Some((name(&line.row), height / 3.0 - line.gap))
    };
    if let Some((row, y)) = seen.or_else(|| state.scroll.fills(id, window).then(next).flatten()) {
        tx.scroll_key_to(row, y);
    }
}

/// Has the pictures of a prompt just sent go on drawing from what the composer
/// held, while their copies are read.
fn keep_pictures(app: &mut App, event: &Value) {
    let Some(session) = event["sessionId"].as_str() else {
        return;
    };
    let Some(chat) = app.store.chats.get(session) else {
        return;
    };
    let server = app.store.server_of(session);
    let images = event["payload"]["images"].as_array().into_iter().flatten();
    let held: Vec<_> = images
        .filter_map(|i| i["path"].as_str())
        .filter_map(|path| {
            Some((
                Picture::url(chat.carried_preview(path)?),
                Picture::file(path).on(server),
            ))
        })
        .collect();
    for (from, copy) in held {
        ui_pictures::carry(app, &from, &copy.key);
    }
}

/// Counts the waits of the chat on screen as each ends, so the next draws a
/// word of its own and none changes its word midway.
fn count_waits(app: &mut App) {
    let Some(id) = app.nav.session.clone() else { return };
    let (Some(turns), Some(chat)) = (app.transcript(&id), app.store.chats.get(&id)) else {
        return;
    };
    let up = tails(app, &id, chat, &turns, &asked(app, &id, &turns), false).contains(&Tail::Working);
    let wait = app.part_mut::<State>().waits.entry(id).or_default();
    wait.before += u64::from(wait.up && !up);
    wait.up = up;
}

/// Keeps the open cards of the chat on screen, for a beat after the last is answered.
fn hold_cards(app: &mut App) {
    let Some(id) = app.nav.session.clone() else { return };
    let Some(turns) = app.transcript(&id) else { return };
    let cards = &mut app.part_mut::<State>().cards;
    if !turns.asks.is_empty() {
        cards.of = Some((id, turns));
        cards.leaving = false;
    } else if cards.of.as_ref().is_some_and(|(of, _)| *of != id) {
        cards.of = None;
    } else if cards.of.is_some() && !cards.leaving {
        cards.leaving = true;
        cards.exits += 1;
        let exit = cards.exits;
        app.after(CARD_EXIT, move |app, _| {
            let cards = &mut app.part_mut::<State>().cards;
            if cards.leaving && cards.exits == exit {
                cards.of = None;
            }
        });
    }
}

/// The transcript whose cards are drawn: this one, or the one just answered.
fn asked(app: &App, id: &str, turns: &Rc<Turns>) -> Rc<Turns> {
    let held = app.part::<State>().and_then(|s| s.cards.of.as_ref());
    match held {
        Some((of, held)) if of == id && turns.asks.is_empty() => held.clone(),
        _ => turns.clone(),
    }
}

/// What follows the turns, top to bottom.
#[derive(Clone, Copy, PartialEq)]
enum Tail {
    Preview,
    Working,
    /// "Waiting on you": what the agent asked and the reader has not answered.
    Waiting,
    Ask(usize),
    Queued,
    Tasks,
    Compacting,
    Retry,
}

impl Tail {
    fn gap(self) -> f32 {
        // The first two sit where the event they stand for will.
        if matches!(self, Tail::Preview | Tail::Working) {
            GAP
        } else {
            TURN_GAP
        }
    }

    fn key(self, asked: &Turns, writing: &str) -> Cow<'static, str> {
        match self {
            Tail::Preview => writing.to_string().into(),
            Tail::Working => "tail/working".into(),
            Tail::Waiting => "tail/waiting".into(),
            Tail::Ask(i) => format!("tail/ask/{}", asked.asks[i].id).into(),
            Tail::Queued => "tail/queued".into(),
            Tail::Tasks => "tail/tasks".into(),
            Tail::Compacting => "tail/compacting".into(),
            Tail::Retry => "tail/retry".into(),
        }
    }
}

fn tails(app: &App, id: &str, chat: &Chat, turns: &Turns, asked: &Turns, waiting: bool) -> Vec<Tail> {
    let busy = app.store.status_of(id) == SessionStatus::InProgress;
    let running = turns.turns.last().is_some_and(|t| t.completed.is_none());
    // Secrets asked for together share the first one's card.
    let asks = asked.asks.iter().enumerate();
    let asks: Vec<usize> = asks
        .filter(|(_, a)| !secret_card(&asked.asks, a).is_empty())
        .map(|(i, _)| i)
        .collect();
    let compacting = busy && note::is_compacting(&chat.events);
    let retrying = busy && note::retrying(chat).is_some();
    let preview = chat.streaming.as_ref().is_some_and(|s| match &s.kind {
        BlockType::ToolUse { name, .. } => !name.is_empty(),
        _ => !s.text.trim().is_empty(),
    });
    // fx says it is working for as long as it writes.
    let rides = app.store.session(id).is_some_and(|s| s.harness == Harness::Fx);
    let waits = app.store.working.contains_key(id);
    let working = busy && waits && !compacting && !retrying && asks.is_empty() && running && (!preview || rides);
    let mut tails = Vec::new();
    let mut add = |shown: bool, tail| tails.extend(shown.then_some(tail));
    add(preview && running, Tail::Preview);
    add(working, Tail::Working);
    add(waiting, Tail::Waiting);
    asks.into_iter().for_each(|i| add(true, Tail::Ask(i)));
    add(!said::queued(app, id).is_empty(), Tail::Queued);
    add(app.store.tasks.get(id).is_some_and(|t| !t.is_empty()), Tail::Tasks);
    add(compacting, Tail::Compacting);
    add(retrying, Tail::Retry);
    tails
}

fn draw_tail(app: &App, id: &str, asked: &Turns, tail: Tail) -> Option<El> {
    let chat = app.store.chats.get(id)?;
    let state = app.part::<State>()?;
    match tail {
        Tail::Preview => preview(app, id, chat),
        Tail::Working => {
            let before = state.waits.get(id).map_or(0, |w| w.before);
            let tokens = app.store.working.get(id).copied().unwrap_or(0);
            Some(note::working(app, id, before, tokens))
        }
        Tail::Waiting => app.draw(Place::Waiting(id)),
        Tail::Ask(i) => app.draw(Place::Ask(asked.asks.get(i)?)),
        Tail::Queued => {
            // Esc and "Now" are for the open chat, which another pane's is not.
            let active = app.nav.session.as_deref() == Some(id);
            Some(said::waiting(app, id, &said::queued(app, id), active))
        }
        Tail::Tasks => {
            // A bot's tasks have a tab of their own; anyone else's are under More.
            let bot = app
                .store
                .session(id)
                .is_some_and(|s| app.store.bot_at(&s.cwd).is_some());
            let tab = if bot { PanelTab::Tasks } else { PanelTab::More };
            Some(note::tasks(app, id, app.store.tasks.get(id)?.len(), tab))
        }
        Tail::Compacting => Some(note::compacting(app, id)),
        Tail::Retry => Some(note::retry(app, id, &note::retrying(chat)?)),
    }
}

/// The block being written now.
fn preview(app: &App, id: &str, chat: &Chat) -> Option<El> {
    let block = chat.streaming.as_ref()?;
    let key = format!("live/{id}");
    match &block.kind {
        BlockType::Text => {
            // By block, as below: a fold opened in one is not the next one's.
            let name = ui_talk::writing(id, &block.block);
            let said = note::reply(app, id, (&name, &name), &block.text, true);
            // As it is once it lands, so that a selection in it stays.
            Some(ui_talk::reply_beside(
                app,
                (&name, &name),
                &scroll::key(id),
                0.0,
                said,
                None,
            ))
        }
        BlockType::Thinking => {
            // By block, or one the reader opened would open every one after it.
            let key = format!("{key}/{}/{}", block.block.message_id, block.block.index);
            note::thought(app, &key, &block.text, false, true)
        }
        BlockType::ToolUse { name, .. } => app.draw(Place::LiveCall(name, &block.text)),
    }
}

/// Every line, worked out again only when the transcript or a fold moved.
fn lines(app: &App, turns: &Rc<Turns>) -> Rc<Vec<Line>> {
    let state = app.part::<State>().expect("made in init");
    let mut held = state.lines.borrow_mut();
    if let Some((of, folded, lines)) = &*held
        && Rc::ptr_eq(of, turns)
        && *folded == state.folded
    {
        return lines.clone();
    }
    let lines = Rc::new(rows::lines(turns, &state.folds, &|id| state.landing.name(id).is_some()));
    *held = Some((turns.clone(), state.folded, lines.clone()));
    lines
}

fn key(state: &State, turns: &Turns, row: &Row) -> String {
    let said = match row {
        Row::Work(t, i) => match &turns.turns[*t].work[*i] {
            Item::Event(e) => Some(e),
            Item::Group(_) => None,
        },
        Row::Final(t) => jump::ends_on(&turns.turns[*t]),
        _ => None,
    };
    if let Some(name) = said.and_then(|e| state.landing.name(&e.id)) {
        return name.into();
    }
    match row {
        Row::Prompt(t) => format!("{}/prompt", turns.turns[*t].key),
        Row::Fold { turn, stretch, .. } => format!("{}/fold", fold_key(&turns.turns[*turn], *stretch)),
        Row::Live {
            turn,
            stretch,
            items,
            goes_on,
        } => format!("{}/live", live_key(&turns.turns[*turn], *stretch, items, *goes_on)),
        Row::Work(t, i) => turns.turns[*t].work[*i].key().into(),
        Row::Card(t, i) => turns.turns[*t].cards[*i].id.clone(),
        Row::Final(t) => format!("{}/final", turns.turns[*t].key),
        Row::Failed(t) => format!("{}/failed", turns.turns[*t].key),
    }
}

/// Whether the chat's own server can't be asked. A cloud machine is neither up
/// nor down: a send wakes it.
fn away(app: &App, id: &str) -> bool {
    let servers = &app.store.servers;
    let server = servers.of(id);
    !servers.up(server) && !servers.is_cloud(server)
}

fn chat(app: &App, id: &str) -> El {
    let look = app.look();
    let blank = || col().w_full().h_full().center();
    let Some(chat) = app.store.chats.get(id) else {
        return blank();
    };
    match &chat.load {
        Load::Ready => {}
        // Read again once the link is back.
        _ if app.store.link != Link::Up => {
            return skeleton::skeleton(app, id, matches!(app.store.link, Link::Down(_)));
        }
        _ if away(app, id) => return skeleton::skeleton(app, id, true),
        Load::Loading => return blank(),
        Load::Failed(why) => return blank().child(kit::empty(look, why.clone())),
    }
    let still = app.part::<State>().and_then(|s| s.still.get(id).cloned());
    let Some(turns) = still.or_else(|| app.transcript(id)) else {
        return blank();
    };
    let lines = lines(app, &turns);
    let asked = asked(app, id, &turns);
    let waiting = app.draw(Place::Waiting(id));
    let tails = Rc::new(tails(app, id, chat, &turns, &asked, waiting.is_some()));
    // Drawn to know whether it is there, so its row takes that one.
    let waiting = RefCell::new(waiting);
    let count = lines.len();
    // Nothing of the turn it follows is drawn: it stands off the one before.
    let apart = lines.last().is_none_or(|l| l.row.turn() + 1 < turns.turns.len());
    let writing = chat.streaming.as_ref().filter(|s| matches!(s.kind, BlockType::Text));
    let of_writing = writing.map(|s| ui_talk::writing(id, &s.block));
    let writing = of_writing.clone().unwrap_or_else(|| "tail/preview".into());
    let keys = (turns.clone(), lines.clone(), tails.clone(), asked.clone(), writing);
    let guessed = (turns.clone(), lines.clone(), column_width(app, id));
    let of = id.to_string();
    // Rows take their height at once, as a page does: what slides is `live`'s own.
    let growth = GrowthSpec {
        spring: Spring::NONE,
        edge: NO_MASK,
    };
    // One selection, as a page is. The rows a drag passed are built to be copied.
    let list = col()
        .key("rows")
        .w_full()
        .growth(growth)
        .selection_group(true)
        .virtual_selection_skip_eager(true);
    let list = ui_markdown::copies_whole(list);
    let list = list.virtual_rows(
        count + tails.len(),
        80.0,
        move |app: &App, i| match keys.1.get(i) {
            Some(line) => Cow::Owned(key(app.part().expect("made in init"), &keys.0, &line.row)),
            None => keys.2[i - count].key(&keys.3, &keys.4),
        },
        move |app: &App, i| match lines.get(i) {
            Some(line) => column(line.gap, draw(app, &of, &turns, &line.row)),
            None => {
                let tail = tails[i - count];
                let drawn = (tail == Tail::Waiting).then(|| waiting.borrow_mut().take()).flatten();
                let drawn = drawn
                    .or_else(|| draw_tail(app, &of, &asked, tail))
                    .unwrap_or_else(rune::el);
                let gap = match i {
                    0 => 0.0,
                    _ if i == count && apart => TURN_GAP,
                    _ => tail.gap(),
                };
                let e = column(gap, drawn);
                match &of_writing {
                    Some(name) if tail == Tail::Preview => watched(e, name, gap),
                    _ => e,
                }
            }
        },
    );
    let guesses = (
        id,
        chat.version,
        app.part::<State>().map(|s| s.folded),
        guessed.2.to_bits(),
    );
    let list = list.virtual_row_estimates_version(guesses);
    let list = list.virtual_row_estimates(move |_: &App, i| {
        let (turns, lines, width) = &guessed;
        guess::height(turns, lines.get(i)?, *width)
    });
    let (mounted, moved, wheeled) = (id.to_string(), id.to_string(), id.to_string());
    let gutter = app.part::<State>().map_or(0.0, |s| s.scroll.gutter(id));
    let scroller = watch_scroller(col(), &root(id))
        .key(scroll::key(id))
        .scroll(ScrollSpec::stick_bottom())
        .w_full()
        .h_full()
        .min_h(0.0)
        .py(scroll::PAD)
        .pr(gutter)
        // Turns still to be read land above these, so they start where they will stand.
        .children(chat.older_before.is_some().then(|| rune::el().key("above").grow(1.0)))
        .child(list)
        .on_mount(move |app: &mut App, tx: &mut Tx| {
            scroll::shown(app, &mounted, tx);
            hold_cards(app);
        })
        .on_scroll_offset_state(move |app: &mut App, pos, tx| scroll::moved(app, &moved, pos, tx));
    // Here and not on the scroller, whose own watch is for its pictures.
    measured(col(), id)
        .key(format!("pane-{id}"))
        // Rune eases what appears, goes or moves. A page does none of it: not for
        // a row, not for another chat. What does move here asks to.
        .transition(Transition::none())
        .instant_changes()
        .w_full()
        .h_full()
        .min_h(0.0)
        .on_wheel(move |app: &mut App, _: WheelEvent, tx: &mut Tx| {
            scroll::wheeled(app, &wheeled, tx);
            false
        })
        .child(look.scroll_bar().fill_viewport(scroller))
        .children(scroll::button(app, id))
}

/// Has `pane` say how wide it is, which the reading column follows.
fn measured(pane: El, id: &str) -> El {
    let id = id.to_string();
    pane.on_layout_tx(move |app: &mut App, [_, y, w, _], tx: &mut Tx| {
        if !app.part_mut::<State>().scroll.laid_out(&id, y, w) {
            tx.live_only();
        }
    })
}

/// Has the reply being written say how tall it is, which it still is as it lands.
fn watched(row: El, name: &str, gap: f32) -> El {
    let name = name.to_string();
    row.on_layout_tx(move |app: &mut App, [_, _, _, h], tx: &mut Tx| {
        app.part_mut::<State>().heights.insert(name.clone(), h - gap);
        tx.live_only();
    })
}

/// The scroller `session`'s pictures are read near the view of.
fn root(session: &str) -> Root {
    Root::chat(session)
}

/// The reading column's width in the chat's pane as it is now.
fn column_width(app: &App, session: &str) -> f32 {
    let laid = ui_base::laid_width(&format!("pane-{session}"));
    app.part::<State>()
        .map_or(COLUMN - 48.0, |s| s.scroll.column(session, laid))
}

/// One row, centred in the reading column under its gap.
fn column(gap: f32, e: El) -> El {
    row()
        .w_full()
        .justify_center()
        .px(24.0)
        .pt(gap)
        .transition(Transition::none())
        .child(col().w_full().max_w(COLUMN - 48.0).child(e))
}

/// The pictures and recordings a shut fold hides. `None` for none.
fn lifted(app: &App, session: &str, turns: &Rc<Turns>, turn: usize, stretch: usize) -> Option<El> {
    let of = &turns.turns[turn];
    let key = fold_key(of, stretch);
    let mut held = app.part::<State>()?.media.borrow_mut();
    if held.0.as_ref().is_none_or(|t| !Rc::ptr_eq(t, turns)) {
        *held = (Some(turns.clone()), HashMap::new());
    }
    let media = held.1.entry(key.clone()).or_insert_with(|| {
        let segments = of.segments(turns);
        let items = segments.get(stretch).map_or(&[][..], |s| s.items);
        let server = app.store.server_of(session);
        let made = segment_media(items, of.final_text.as_deref(), turns);
        made.iter().filter_map(Media::of).map(|m| m.on(server)).collect()
    });
    media_row(app, &format!("{key}/media"), Some(&root(session)), media)
}

fn draw(app: &App, session: &str, turns: &Rc<Turns>, line: &Row) -> El {
    let drawn = match line {
        Row::Prompt(t) => turns.turns[*t].prompt.as_ref().map(|e| said::prompt(app, session, e)),
        Row::Fold {
            turn,
            stretch,
            label,
            open,
            live,
        } => {
            let key = fold_key(&turns.turns[*turn], *stretch);
            let fold = note::fold(app, &key, label, *open);
            let lifted = (!open && !live).then(|| lifted(app, session, turns, *turn, *stretch));
            Some(match lifted.flatten() {
                Some(media) => col().w_full().gap(GAP).child(fold).child(media),
                None => fold,
            })
        }
        Row::Work(t, i) => Some(work(app, session, turns, &turns.turns[*t].work[*i])),
        Row::Live {
            turn,
            stretch,
            items,
            goes_on,
        } => {
            let of = live::Stretch {
                session: session.into(),
                turns: turns.clone(),
                turn: *turn,
                items: items.clone(),
                key: live_key(&turns.turns[*turn], *stretch, items, *goes_on).into(),
            };
            Some(live::live(app, &of, |item| work(app, session, turns, item)))
        }
        Row::Card(t, i) => app.draw(Place::Row(session, &turns.turns[*t].cards[*i])),
        Row::Final(t) => {
            let turn = &turns.turns[*t];
            let said = turn.final_text.as_deref();
            said.map(|said| {
                let last = jump::last_said(turn);
                let ends = jump::ends_on(turn);
                let name = ends.and_then(|e| named(app, &e.id));
                let key = name.map_or_else(|| format!("{}/final", turn.key), str::to_string);
                let message = last.map_or(&key, |e| &e.id);
                let drawn = note::reply(app, session, (&key, message), said, false);
                match last {
                    Some(event) => replyable(app, session, (&event.id, name.unwrap_or(&event.id)), said, drawn),
                    None => drawn,
                }
            })
        }
        Row::Failed(t) => turns.turns[*t].completed.as_ref().map(|e| note::failed(app, e)),
    };
    drawn.unwrap_or_else(rune::el)
}

/// One item of a turn's work.
fn work(app: &App, session: &str, turns: &Turns, item: &Item) -> El {
    let quiet = |s: String| {
        let c = app.look().c.muted_foreground;
        text(s).font(type_::CHAT).color(c).truncate()
    };
    let pending = item
        .events()
        .iter()
        .any(|e| matches!(&e.payload, P::ToolCallStarted { call_id, .. } if turns.result(call_id).is_none()));
    let event = match item {
        Item::Event(e) => e,
        Item::Group(g) => {
            let drawn = app.draw(Place::Work(session, turns, item));
            return drawn.unwrap_or_else(|| quiet(tools::group_label(&g.name, g.targets, pending)));
        }
    };
    let drawn = match &event.payload {
        P::ToolCallStarted {
            name,
            tool_type,
            input,
            title,
            ..
        } => app.draw(Place::Work(session, turns, item)).or_else(|| {
            let of = title.clone().or_else(|| tools::summary(name, *tool_type, input));
            let words = format!("{} {}", tools::label(name, pending), of.unwrap_or_default());
            Some(quiet(words))
        }),
        _ => words(app, session, event)
            .or_else(|| app.draw(Place::Work(session, turns, item)))
            .or_else(|| app.draw(Place::Row(session, event))),
    };
    drawn.unwrap_or_else(rune::el)
}

/// The name the message `event` keeps from when it was written.
fn named<'a>(app: &'a App, event: &str) -> Option<&'a str> {
    app.part::<State>()?.landing.name(event)
}

/// The message `event`, called `name` and drawn as `body`, with what replies to it. A settled
/// chat takes no reply.
fn replyable(app: &App, session: &str, (event, name): (&str, &str), said: &str, body: El) -> El {
    let open = app.store.session(session).is_some_and(|s| !s.archived);
    let reply = open.then(|| {
        let (session, event, said) = (session.to_string(), event.to_string(), said.to_string());
        Rc::new(move |app: &mut App, tx: &mut Tx| {
            let to = ReplyRef {
                event_id: Some(event.clone()),
                text: said.clone(),
                question_id: None,
                task_id: None,
                need: None,
            };
            ui_talk::set_reply(app, &session, to, tx);
        }) as ui_talk::Reply
    });
    let pane = app.part::<State>().map_or(0.0, |s| s.scroll.width(session));
    ui_talk::reply_beside(app, (event, name), &scroll::key(session), pane, body, reply)
}

/// A prompt, a reply, a thought or a notice. `None` for anything else.
fn words(app: &App, session: &str, event: &Event) -> Option<El> {
    match &event.payload {
        P::UserMessage { .. } => Some(said::prompt(app, session, event)),
        P::AssistantText { text, .. } => {
            let key = named(app, &event.id).unwrap_or(&event.id);
            let drawn = note::reply(app, session, (key, &event.id), text, false);
            Some(match &event.subagent {
                Some(_) => drawn,
                None => replyable(app, session, (&event.id, key), text, drawn),
            })
        }
        P::Reasoning { text, encrypted, .. } => {
            let thought = note::thought(app, &event.id, text, *encrypted, false);
            Some(thought.unwrap_or_else(rune::el))
        }
        _ => note::line(app, event),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use ui_base::store::fixture::{event_json, session_json};

    use super::*;

    /// A chat whose turn runs, and what the server says next.
    fn running() -> (App, impl FnMut(&mut App, &str, Value)) {
        let mut app = App::bare();
        let at = "2026-01-01T00:00:00Z";
        app.store.land_sessions(json!([session_json(
            "s",
            "One",
            at,
            json!({ "status": "in_progress" })
        )]));
        let mut item = session_json("s", "One", at, json!({ "status": "in_progress" }));
        item["events"] = json!([]);
        item["olderBefore"] = Value::Null;
        app.store.open("s");
        app.store.land_transcript("s", Ok(item));
        app.nav.session = Some("s".into());
        app.part_mut::<State>();
        let mut seq = 0;
        let hear = move |app: &mut App, kind: &str, more: Value| {
            seq += 1;
            let mut payload = json!({ "type": kind });
            payload
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            app.store
                .event("agent_event", &event_json("s", &format!("e{seq}"), seq, payload));
            count_waits(app);
        };
        (app, hear)
    }

    fn block(kind: &str) -> Value {
        json!({ "delta": "block_start", "block": { "messageId": "m", "index": 0 }, "blockType": { "type": kind } })
    }

    /// Hears a shortcut after the chat, where the chat let it by.
    struct After;

    #[derive(Default)]
    struct Heard(usize, [rune::TextEdit; 3]);

    impl Part for After {
        fn id(&self) -> &'static str {
            "after"
        }

        fn key(&self, _: &KeyEvent, app: &mut App, _: &mut Tx) -> bool {
            app.part_mut::<Heard>().0 += 1;
            false
        }
    }

    #[test]
    fn the_queues_chord_leaves_another_fields_own_to_it() {
        let mut app = App::with_parts(&[&Transcript, &After]);
        app.nav.page = Page::Task;
        app.nav.session = Some("s".into());
        let mut item = session_json("s", "One", "2026-01-01T00:00:00Z", json!({ "status": "in_progress" }));
        item["harness"] = json!(Harness::OpenCode);
        app.store.land_sessions(json!([item]));
        let queued = json!([{ "id": "q", "sessionId": "s", "text": "next", "attachmentPaths": [] }]);
        app.store
            .event("queue_changed", &json!({ "sessionId": "s", "queued": queued }));
        let key = KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods {
                cmd: true,
                ..rune::Mods::NONE
            },
        };
        app.part_mut::<Heard>();
        app.stage((400.0, 300.0), |app| {
            let spot = |key: &'static str| row().key(key).size(20.0, 20.0).focusable(true);
            let field = |i: usize| {
                rune::text_input(&app.part::<Heard>().unwrap().1[i], type_::PROMPT)
                    .key(["composer-s", "secret", "comment/DRA-1"][i])
                    .label("Field")
                    .w(100.0)
                    .on_edit(move |app: &mut App| &mut app.part_mut::<Heard>().1[i])
            };
            col()
                .children([0, 1, 2].map(field))
                .child(spot("button"))
                .child(col().key(QUESTION_FORM).child(spot("choice")))
        });
        let mut window = ui_base::offscreen(app);
        window.frame(0.0);
        let heard = |window: &rune::Runtime<App>| window.state.part::<Heard>().map_or(0, |h| h.0);
        let mut press = |field: Option<&'static str>, at: f64| {
            window.update(move |_, tx| match field {
                Some(field) => tx.focus(field, false),
                None => tx.blur(),
            });
            window.frame(at);
            window.key(key.clone());
            window.frame(at + 0.1);
            heard(&window)
        };
        assert_eq!(press(None, 1.0), 0);
        assert_eq!(press(Some("composer-s"), 2.0), 0);
        assert_eq!(press(Some("button"), 3.0), 0, "or it would be pressed too");
        assert_eq!(press(Some("secret"), 3.5), 0, "or it would be sent as it is");
        assert_eq!(press(Some("comment/DRA-1"), 4.0), 1);
        assert_eq!(press(Some("choice"), 5.0), 2);
    }

    /// Or a card up before the chat was opened would leave with no fade.
    #[test]
    fn a_card_already_up_is_held_as_its_chat_opens() {
        let (mut app, _) = running();
        let asked = json!({
            "type": "permission_requested", "requestId": "r", "toolUseId": "t1", "toolName": "Bash",
            "input": { "command": "ls" }, "suggestions": [], "options": [],
        });
        app.store.event("agent_event", &event_json("s", "ask", 1, asked));
        assert!(app.part::<State>().unwrap().cards.of.is_none());
        Transcript.frame(0.0, &mut app, &mut Tx::default());
        assert!(app.part::<State>().unwrap().cards.of.is_some());
    }

    #[test]
    fn a_wait_keeps_its_word_and_the_next_draws_another() {
        let (mut app, mut hear) = running();
        let before = |app: &App| app.part::<State>().unwrap().waits["s"].before;
        hear(&mut app, "user_message", json!({ "text": "go" }));
        hear(&mut app, "turn_started", json!({}));
        hear(&mut app, "model_request_started", json!({}));
        hear(&mut app, "background_tasks_changed", json!({ "tasks": [] }));
        hear(&mut app, "delta", block("thinking"));
        assert!(app.part::<State>().unwrap().waits["s"].up);
        assert_eq!(before(&app), 0, "one wait all along");
        hear(&mut app, "delta", block("text"));
        hear(
            &mut app,
            "assistant_text",
            json!({ "text": "Hi.", "block": { "messageId": "m", "index": 0 } }),
        );
        hear(&mut app, "model_request_started", json!({}));
        assert_eq!(before(&app), 1);
    }
}

#[cfg(test)]
mod landing_tests;

#[cfg(test)]
mod scroll_tests;

#[cfg(test)]
mod open_tests;
