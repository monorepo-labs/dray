//! The posts as they stand on the page: each kept with what the reader did to
//! it, for a while after they dealt with it and as long as they write in it.

use std::cmp::Reverse;
use std::time::Duration;

use rune::Tx;
use ui_base::dray_core::analytics::FeedCount;
use ui_base::store::request_of;
use ui_base::{Action, App, Page};
use ui_editor::Editor;

use crate::gather::{self, About, Body, Fresh, Who};
use crate::posts::{Post, What, question_key};
use crate::{State, count, on_screen, view};

/// How long a post stays once the reader has dealt with it.
const STAYS: Duration = Duration::from_secs(15);
/// Fading out and closing up, `Leaving` in `frames/_feed/feed.tsx`.
pub const LEAVES: f64 = 0.42;

pub struct Item {
    pub post: Post,
    pub session: String,
    pub who: Who,
    pub about: Option<About>,
    pub body: Body,
    /// It is a post no more: answered or read somewhere, or its machine is gone.
    pub gone: bool,
    /// The reader liked it, answered it or wrote back, so it no longer waits.
    pub done: bool,
    /// The reader had it in view.
    shown: bool,
    /// Counted as read or answered anywhere but here.
    dealt: bool,
    /// Its time is up.
    over: bool,
    /// Which timer is the one running.
    turn: u64,
    leaving: Option<Leaving>,
    pub mine: Mine,
}

/// What the reader did to a post.
#[derive(Default)]
pub struct Mine {
    pub liked: bool,
    pub said: Vec<String>,
    pub answer: Option<String>,
    pub error: Option<String>,
    pub replying: bool,
    pub editor: Option<Editor>,
    /// The box has had the caret since it opened, so losing it says something.
    pub focused: bool,
}

#[derive(Clone, Copy)]
enum Leaving {
    Asked,
    Since(f64),
}

impl Item {
    /// A post the reader has done nothing to.
    pub fn new(fresh: Fresh) -> Item {
        Item {
            post: fresh.post,
            session: fresh.session,
            who: fresh.who,
            about: fresh.about,
            body: fresh.body,
            gone: false,
            done: false,
            shown: false,
            dealt: false,
            over: false,
            turn: 0,
            leaving: None,
            mine: Mine::default(),
        }
    }

    /// Whether it still wants something of the reader.
    pub fn waits(&self) -> bool {
        !self.gone && !self.done && self.leaving.is_none()
    }

    /// It holds a question that is answered in words.
    pub fn asks_words(&self) -> bool {
        matches!(&self.body, Body::Said { questions, .. } if !questions.is_empty())
    }

    /// A message, and nothing in it to answer.
    pub fn finished(&self) -> bool {
        matches!(&self.body, Body::Said { questions, .. } if questions.is_empty())
    }

    /// The words written under it and not sent, which it no longer has.
    pub fn take_draft(&mut self) -> Option<String> {
        let text = self.mine.editor.take()?.value().trim().to_string();
        Some(text).filter(|t| !t.is_empty())
    }

    /// Words are written under it and not sent.
    pub fn drafted(&self) -> bool {
        self.mine.editor.as_ref().is_some_and(|e| !e.value().trim().is_empty())
    }

    /// Has it stay: what the reader did never landed, or they are writing.
    pub fn stop_timer(&mut self) {
        self.turn += 1;
        self.over = false;
    }

    /// Its key and its timer, where one runs.
    #[cfg(test)]
    pub fn timer(&self) -> Option<(String, u64)> {
        (self.done && !self.over && !self.mine.replying).then(|| (self.post.key.clone(), self.turn))
    }

    /// How far it is out of the page at `clock`, 0 to 1.
    pub fn left(&self, clock: f64) -> f64 {
        match self.leaving {
            Some(Leaving::Since(at)) => ((clock - at) / LEAVES).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    /// It is on its way out of the page.
    pub fn is_leaving(&self) -> bool {
        self.leaving.is_some()
    }

    /// Nothing keeps it here but the reader's own words.
    fn due(&self) -> bool {
        (self.gone && !self.done) || self.over
    }
}

/// The post with this key.
pub fn find<'a>(app: &'a mut App, key: &str) -> Option<&'a mut Item> {
    let items = &mut app.part_mut::<State>().items;
    items.iter_mut().find(|i| i.post.key == key)
}

/// The post being written in: the one with the caret, else the last one open.
pub fn typing(items: &[Item]) -> Option<&Item> {
    let open = || items.iter().filter(|i| i.mine.replying);
    let has_caret = |i: &&Item| i.mine.editor.as_ref().is_some_and(Editor::focused);
    open().find(has_caret).or_else(|| open().last())
}

/// A question left before its message was known goes by its own key, and keeps it
/// once the message is: a new one would take the reader's words with the old.
fn settle_key(items: &[Item], post: &mut Post) {
    let here = |key: &str| items.iter().any(|i| i.post.key == key);
    if let What::Said { questions, .. } = &post.what
        && !here(&post.key)
        && let Some(key) = questions.iter().map(|q| question_key(q)).find(|k| here(k))
    {
        post.key = key;
    }
}

/// What sorts the newest post first, by key where two came at once.
fn newer(post: &Post) -> Reverse<(i64, &str)> {
    Reverse((post.at, &post.key))
}

/// Counts the posts that have come into view, each once.
pub fn show(app: &mut App) {
    if !on_screen(app) {
        // The list tells it again as the page comes back.
        if app.nav.page != Page::Feed {
            app.part_mut::<State>().in_view = 0..0;
        }
        return;
    }
    let state = app.part_mut::<State>();
    let rows = state.in_view.clone();
    let mut new = 0;
    for item in state.items.iter_mut().take(rows.end).skip(rows.start) {
        new += u32::from(!std::mem::replace(&mut item.shown, true));
    }
    (0..new).for_each(|_| count(app, FeedCount::Shown));
}

/// What the reader did about a post that is gone anywhere but here, if that is
/// why it is: its machine may be off, or its task settled.
fn elsewhere(app: &App, item: &Item) -> Option<FeedCount> {
    let (store, id) = (&app.store, item.session.as_str());
    let here = store.session(id).is_some_and(|i| !i.archived) && app.may_announce(id);
    if !here || app.machines.servers.shown_offline(store.server_of(id)) {
        return None;
    }
    match &item.body {
        Body::Ask(ask) => {
            let open = store.asks_of(id).any(|a| request_of(a) == request_of(ask));
            (!open).then_some(FeedCount::AnsweredElsewhere)
        }
        Body::Said { questions, .. } if !questions.is_empty() => {
            let mut open = store.questions.of(id).iter().chain(store.questions.in_view(id));
            (!open.any(|q| questions.contains(&q.id))).then_some(FeedCount::AnsweredElsewhere)
        }
        Body::Said { .. } => (!store.unread(id)).then_some(FeedCount::ReadElsewhere),
    }
}

/// Takes in the posts there are now. One the reader is on, or writes in, stays
/// where it is on screen whatever comes in above it.
pub fn merge(app: &mut App, fresh: Vec<Fresh>, tx: &mut Tx) {
    let shown = on_screen(app);
    let state = app.part_mut::<State>();
    let mut came = Vec::new();
    for item in &mut state.items {
        item.gone = true;
    }
    for mut fresh in fresh {
        settle_key(&state.items, &mut fresh.post);
        let Some(item) = state.items.iter_mut().find(|i| i.post.key == fresh.post.key) else {
            came.push(fresh);
            continue;
        };
        item.gone = false;
        (item.who, item.about) = (fresh.who, fresh.about);
        // What the reader answered stays above their answer.
        if !item.done {
            item.body = fresh.body;
            item.leaving = None;
        }
    }
    let on = state.writing.clone().or_else(|| state.hovered.clone());
    let held = on.and_then(|key| state.items.iter().find(|i| i.post.key == key));
    let above = held.filter(|i| shown && came.iter().any(|c| newer(&c.post) < newer(&i.post)));
    if let Some(key) = above.map(|i| i.post.key.clone()) {
        tx.keep_on_screen(view::post_key(&key));
        if state.scrolled.get() < 1.0 || state.pushed.is_some() {
            state.pushed = Some(None);
        }
    }
    state.items.extend(came.into_iter().map(Item::new));
    state.items.sort_by(|a, b| newer(&a.post).cmp(&newer(&b.post)));
    let left = crate::state(app).items.iter();
    let left = left.filter(|i| i.gone && i.shown && !i.done && !i.dealt);
    let left = left.filter_map(|i| Some((i.post.key.clone(), elsewhere(app, i)?)));
    for (key, what) in left.collect::<Vec<_>>() {
        find(app, &key).expect("just there").dealt = true;
        count(app, what);
    }
    sweep(app, tx);
}

/// Has the post `question` is in on the page again, with why it could not be put
/// away.
pub fn come_back(app: &mut App, question: &str, why: String, tx: &mut Tx) {
    let fresh = gather::posts(app);
    merge(app, fresh, tx);
    let mut items = app.part_mut::<State>().items.iter_mut();
    let holds =
        |i: &&mut Item| matches!(&i.body, Body::Said { questions, .. } if questions.iter().any(|q| q == question));
    if let Some(item) = items.find(holds) {
        item.mine.error = Some(why);
        // Counted before it left.
        item.shown = true;
    }
}

/// Notes where holding a post in place left the list, as it moves.
pub fn settle_push(app: &mut App, at: f32) {
    let state = app.part_mut::<State>();
    if state.pushed == Some(None) && at > 0.0 {
        state.pushed = Some(Some(at));
    }
}

/// The pointer has left the list: what came in above it slides in, unless the
/// reader is writing, or has gone somewhere of their own since.
pub fn let_go(app: &mut App, tx: &mut Tx) {
    let state = app.part_mut::<State>();
    if state.writing.is_some() {
        return;
    }
    if let Some(at) = state.pushed.take()
        && at.is_none_or(|at| (state.scrolled.get() - at).abs() < 1.0)
    {
        tx.scroll_to_y(view::LIST, 0.0);
    }
}

/// Has a post the reader has dealt with leave in a while, counted from now. Not
/// while its reply box is open: shutting that, or sending, starts the count.
pub fn start_timer(app: &mut App, key: &str) {
    let Some(item) = find(app, key) else { return };
    item.stop_timer();
    if !item.done || item.mine.replying {
        return;
    }
    let (turn, key) = (item.turn, key.to_string());
    app.after(STAYS, move |app, tx| time_up(app, &key, turn, tx));
}

/// Ends the timer numbered `turn`, unless a newer one runs.
pub fn time_up(app: &mut App, key: &str, turn: u64, tx: &mut Tx) {
    if let Some(item) = find(app, key).filter(|i| i.turn == turn) {
        item.over = true;
        sweep(app, tx);
    }
}

/// Sends off every post whose time has come. One with its reply box open stays, and
/// so does one above the caret, which would take the reader's words up with it. Words
/// in a shut box hold a post the reader has not dealt with: it may only be out of
/// reach.
pub fn sweep(app: &mut App, tx: &mut Tx) {
    let mut leaves = Vec::new();
    let state = app.part_mut::<State>();
    let writing = state
        .items
        .iter()
        .position(|i| state.writing.as_ref() == Some(&i.post.key));
    for (at, item) in state.items.iter_mut().enumerate() {
        let kept = item.mine.replying || (item.drafted() && !item.over);
        let waits = kept || writing.is_some_and(|w| at <= w);
        if !item.due() || item.is_leaving() || waits {
            continue;
        }
        if item.over && !item.gone && item.asks_words() {
            // It asked more than one thing, and only some of it is answered.
            (item.over, item.done) = (false, false);
            state.basis = None;
            continue;
        }
        leaves.push(item.post.key.clone());
    }
    leaves.iter().for_each(|key| leave(app, key, tx));
}

/// Has a post leave, at once where nobody can see it go. Words left in its box go
/// to its chat's own.
pub fn leave(app: &mut App, key: &str, tx: &mut Tx) {
    let unsent = find(app, key).and_then(|i| Some((i.who.chat.clone(), i.take_draft()?)));
    if let Some((chat, text)) = unsent {
        let composer = Some(chat);
        app.act(Action::AppendDraft { composer, text }, tx);
    }
    let still = app.window.get().reduced_motion;
    if on_screen(app) && !still {
        if let Some(item) = find(app, key) {
            item.leaving.get_or_insert(Leaving::Asked);
            item.mine.replying = false;
        }
    } else {
        let state = app.part_mut::<State>();
        state.items.retain(|i| i.post.key != key);
        state.pushed = None;
    }
}

/// Moves the posts that are leaving. True while any is.
pub fn tick(app: &mut App, tx: &mut Tx) -> bool {
    let shown = on_screen(app);
    let state = app.part_mut::<State>();
    if !state.items.iter().any(Item::is_leaving) {
        return false;
    }
    let clock = state.clock;
    for item in &mut state.items {
        if let Some(leaving @ Leaving::Asked) = &mut item.leaving {
            *leaving = Leaving::Since(clock);
        }
    }
    let before = state.items.len();
    state
        .items
        .retain(|i| !i.is_leaving() || (shown && i.left(clock) < 1.0));
    if state.items.len() < before && state.writing.is_none() {
        // The room under a post held in place, or the rest end up above the page.
        state.pushed = None;
    }
    if state.items.iter().any(Item::is_leaving) {
        tx.wake_after(Duration::ZERO);
    }
    true
}
