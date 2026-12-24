//! Which card number keys and Return reach (`lib/cardKeys.ts`). Several can be
//! up at once, and a keystroke must reach exactly one: the open chat's own, then
//! one beside it, unless the reader clicked another. A pane without the focus is
//! neither, so its cards take no key.

use rune::{El, Key, KeyEvent, PointerButton, PointerEvent, Tx};
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P};
use ui_base::store::request_of;
use ui_base::{App, Page, View, kit};

use crate::{State, own, permission, question};

/// How a card stands to the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    /// The keys reach this one.
    pub owns: bool,
    /// And it has company, so it has to say so.
    pub contested: bool,
}

/// The cards still to answer, those of the open chat first.
fn waiting(app: &App) -> Vec<&AgentEvent> {
    let Some(state) = app.part::<State>() else {
        return Vec::new();
    };
    let chat = app.nav.session.as_deref().filter(|_| app.nav.view == View::Chat);
    let ours = chat.into_iter().flat_map(|id| app.store.asks_of(id));
    let asked = |request: &String| {
        app.store
            .asks
            .iter()
            .find(|a| request_of(a) == Some(request) && !own(app, a))
    };
    ours.chain(state.crew.iter().filter_map(asked))
        .filter(|a| request_of(a).is_some_and(|r| !state.sent.contains(r)))
        .collect()
}

fn owner<'a>(app: &App, waiting: &[&'a AgentEvent]) -> Option<&'a AgentEvent> {
    let clicked = app.part::<State>()?.preferred.as_deref();
    let clicked = waiting.iter().find(|a| clicked.is_some() && request_of(a) == clicked);
    clicked.or(waiting.first()).copied()
}

pub fn reach(app: &App, request: &str) -> Reach {
    let waiting = waiting(app);
    Reach {
        owns: owner(app, &waiting).and_then(request_of) == Some(request),
        contested: waiting.len() > 1,
    }
}

/// A click anywhere on `card` gives it the keys, and one beside the chat is
/// known by being on screen.
pub fn claims(request: &str, card: El, beside: bool) -> El {
    let clicked = request.to_string();
    let card = card.on_any_press(move |app: &mut App, _: PointerButton, _: PointerEvent, tx: &mut Tx| {
        // Not by its box, which runs on under the cards it is scrolled behind.
        if tx.is_hovered(&format!("ask:{clicked}")) {
            app.part_mut::<State>().preferred = Some(clicked.clone());
        }
    });
    if !beside {
        return card;
    }
    let (came, went) = (request.to_string(), request.to_string());
    card.on_mount(move |app: &mut App, _: &mut Tx| {
        let crew = &mut app.part_mut::<State>().crew;
        if !crew.contains(&came) {
            crew.push(came.clone());
        }
    })
    .on_unmount(move |app: &mut App, _: &mut Tx| {
        let state = app.part_mut::<State>();
        state.crew.retain(|r| *r != went);
        state.preferred.take_if(|r| *r == went);
    })
}

/// A key nothing focused took.
pub fn press(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = key.mods;
    if mods.cmd || mods.ctrl || mods.alt || mods.shift || tx.key_repeat() {
        return false;
    }
    let digit = digit(key);
    if digit.is_none() && key.key != Key::Enter {
        return false;
    }
    // A field keeps what it is typed, a form answers its own keys, and a menu,
    // a dialog or a page over the chat has them all.
    let elsewhere = app.nav.page != Page::Task || app.nav.settings_open() || app.menu.is_some();
    if elsewhere || tx.text_focused() || tx.focus_within(question::FORM) || kit::in_dialog(tx) {
        return false;
    }
    let Some(ask) = owner(app, &waiting(app)).cloned() else {
        return false;
    };
    match &ask.payload {
        P::PermissionRequested { .. } => permission::key(app, &ask, digit),
        P::QuestionsAsked { questions, .. } => question::hand_in(app, &ask, questions, key, tx),
        _ => false,
    }
}

/// 1 to 9, as an index from 0.
pub fn digit(key: &KeyEvent) -> Option<usize> {
    let Key::Text(text) = &key.key else { return None };
    match text.as_bytes() {
        [n @ b'1'..=b'9'] => Some((n - b'1') as usize),
        _ => None,
    }
}
