//! The posts as they stand on the page: each kept with what the reader did to
//! it, for its minute after they dealt with it and while they write in it.

use std::time::Duration;

use rune::Tx;
use ui_base::App;
use ui_editor::Editor;

use crate::gather::{About, Body, Fresh, Who};
use crate::posts::{Post, What, question_key};
use crate::{State, on_screen, state, view};

/// How long a post stays once the reader has dealt with it.
const MINUTE: Duration = Duration::from_secs(60);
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
    /// Its minute is up.
    over: bool,
    /// Which minute is the one running.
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
    fn new(fresh: Fresh) -> Item {
        Item {
            post: fresh.post,
            session: fresh.session,
            who: fresh.who,
            about: fresh.about,
            body: fresh.body,
            gone: false,
            done: false,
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

    pub fn drafted(&self) -> bool {
        self.mine.editor.as_ref().is_some_and(|e| !e.value().trim().is_empty())
    }

    /// Calls off its minute: what the reader did never landed.
    pub fn end_minute(&mut self) {
        self.turn += 1;
        self.over = false;
    }

    /// Its key and its minute, where one runs.
    #[cfg(test)]
    pub fn minute(&self) -> Option<(String, u64)> {
        (self.done && !self.over).then(|| (self.post.key.clone(), self.turn))
    }

    /// How far it is out of the page at `clock`, 0 to 1.
    pub fn left(&self, clock: f64) -> f64 {
        match self.leaving {
            Some(Leaving::Since(at)) => ((clock - at) / LEAVES).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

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

/// How many posts are drawn before the reader scrolls to the rest.
pub const STEP: usize = 20;

/// How many of the posts are drawn: those scrolled to, and any being written in.
pub fn shown(state: &State) -> usize {
    let writing = state.items.iter().rposition(|i| i.mine.replying);
    let least = writing.map_or(0, |at| at + 1);
    state.opened.max(STEP).max(least).min(state.items.len())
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
    let held = held.map(|i| (i.post.key.clone(), i.post.at));
    let above = held.filter(|(_, at)| shown && came.iter().any(|c| c.post.at > *at));
    if let Some((key, _)) = above {
        tx.keep_on_screen(view::post_key(&key));
        if state.scrolled.get() < 1.0 || state.pushed.is_some() {
            state.pushed = Some(None);
        }
    }
    state.items.extend(came.into_iter().map(Item::new));
    let order = |i: &Item| (std::cmp::Reverse(i.post.at), std::cmp::Reverse(i.post.key.clone()));
    state.items.sort_by_cached_key(order);
    sweep(app);
}

/// Notes where holding a post in place left the list, a frame after it did.
pub fn settle_push(app: &mut App, tx: &mut Tx) -> bool {
    let state = app.part_mut::<State>();
    if state.pushed == Some(None) {
        let at = state.scrolled.get();
        if at > 0.0 {
            state.pushed = Some(Some(at));
        } else {
            tx.wake_after(Duration::from_millis(16));
        }
    }
    false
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

/// Starts a dealt-with post's minute over.
pub fn start_minute(app: &mut App, key: &str) {
    let Some(item) = find(app, key) else { return };
    item.turn += 1;
    item.over = false;
    let (turn, key) = (item.turn, key.to_string());
    app.after(MINUTE, move |app, _| minute_over(app, &key, turn));
}

/// Ends the minute numbered `turn`, unless a newer one runs.
pub fn minute_over(app: &mut App, key: &str, turn: u64) {
    if let Some(item) = find(app, key).filter(|i| i.turn == turn) {
        item.over = true;
        sweep(app);
    }
}

/// Sends off every post whose time has come. One with unsent words stays, and so
/// does one above the caret, which would take the reader's words up with it.
pub fn sweep(app: &mut App) {
    let mut leaves = Vec::new();
    let state = app.part_mut::<State>();
    let writing = state
        .items
        .iter()
        .position(|i| state.writing.as_ref() == Some(&i.post.key));
    for (at, item) in state.items.iter_mut().enumerate() {
        let waits = item.drafted() || writing.is_some_and(|w| at <= w);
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
    leaves.iter().for_each(|key| leave(app, key));
}

/// Has a post leave, at once where nobody can see it go.
pub fn leave(app: &mut App, key: &str) {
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
