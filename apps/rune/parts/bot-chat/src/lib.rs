//! A bot's chat (`BotTranscript.tsx`, `BotWelcome.tsx`): a messenger, where
//! every other task's is a transcript.
//!
//! `items` works out what there is to draw, `chat` lines it up from every
//! session the chat has had, and `view` draws it. `scroll` keeps the reader's
//! place and `seek` finds a message further back. What a message can carry (a
//! reply, a reaction, a name) is `ui-talk`'s, for the other chats to share.

mod bubble;
mod chat;
mod items;
mod learned;
mod run;
mod scroll;
mod seek;
mod sends;
mod tail;
mod talk;
mod view;
mod welcome;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rune::{El, KeyEvent, Tx};
use ui_base::dray_core::store::SessionStatus;
use ui_base::{Action, App, Page, Part, Place, Shortcut, Value, View, pressed};
use ui_markdown::Reading;

pub struct BotChat;

/// Something done to the chat, for a scene to be drawn in.
pub enum Pose<'a> {
    /// A run of rows opened, by its first one's key.
    Open(&'a str),
    /// A lesson pressed, by its key, and with what came of an undo.
    Lesson(&'a str, Option<&'a str>),
    /// A quote pressed, to this message.
    Jump(&'a str),
    /// The chat was opened with replies unread.
    Unread,
}

/// Puts the chat on screen in `pose`.
pub fn pose(app: &mut App, pose: Pose) {
    let tx = &mut Tx::default();
    let Some(id) = on_screen(app) else { return };
    app.part_mut::<State>().visit = app.nav.visit;
    match pose {
        Pose::Open(key) => {
            run::set_open(app, key, true);
        }
        Pose::Lesson(key, error) => {
            learned::toggle(app, key, Value::Null, tx);
            learned::lesson(app, key).error = error.map(String::from);
        }
        Pose::Jump(event) => seek::start(app, &id, seek::For::Message(event.into()), tx),
        Pose::Unread => {
            app.part_mut::<State>().unread = chat::Unread::opened(Some(id.clone()));
            chat::settle_unread(app, &id);
        }
    }
}

/// What the reader opened, and where they are.
#[derive(Default)]
struct State {
    /// The visit all this is of. Left and come back to, a chat starts folded.
    visit: u64,
    /// Runs of rows opened, by row, and a lesson opened while alone.
    opened: HashSet<String>,
    lessons: HashMap<String, learned::Lesson>,
    scroll: scroll::Scroll,
    landing: ui_talk::Landing,
    cards: tail::Cards,
    unread: chat::Unread,
    seek: seek::Seek,
    /// The width a new bot's chat has, 0 before its first layout.
    welcome: f32,
    /// The sessions from before this one, as the store was last told.
    earlier: Vec<String>,
    commands: RefCell<items::Commands>,
    built: RefCell<Option<(chat::Key, Rc<chat::Chat>)>>,
}

impl Part for BotChat {
    fn id(&self) -> &'static str {
        "bot-chat"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            // Left to the transcript, whose skeleton stands in for either.
            Place::View(View::Chat, id) if view::unreached(app, id) => None,
            Place::View(View::Chat, id) => chat::bot_of(app, id).map(|_| view::view(app, id)),
            Place::Replying(id) => ui_talk::reply_strip(app, id),
            Place::Welcome => app.welcome_bot().map(|bot| welcome::welcome(app, bot)),
            _ => None,
        }
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::OpenBot(id) => {
                // Before it opens, which marks it read.
                let bot = app.store.bots.iter().find(|b| b.id == *id);
                let chat = bot.and_then(|b| app.store.bot_session(b));
                let chat = chat.map(|s| s.session_id.clone());
                let chat = chat.filter(|id| app.store.status_of(id) == SessionStatus::Completed);
                app.part_mut::<State>().unread = chat::Unread::opened(chat);
                false
            }
            Action::LightTask(task) => {
                let Some(id) = on_screen(app) else {
                    let (id, alone) = (task.clone(), false);
                    app.act(Action::OpenTask { id, alone }, tx);
                    return true;
                };
                seek::start(app, &id, seek::For::Task(task.clone()), tx);
                true
            }
            _ => false,
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        if (app.nav.page, app.nav.view) != (Page::Task, View::Chat) {
            return false;
        }
        let Some(id) = on_screen(app) else {
            return false;
        };
        if pressed(app, Shortcut::ChatBottom, key, tx) {
            scroll::to_end(app, &id, tx);
            return true;
        }
        ui_base::scroll_chat(&id, key, tx)
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        if name == "agent_event" {
            let chat = payload["sessionId"].as_str().and_then(|id| app.store.chats.get(id));
            let streaming = chat.and_then(|c| c.streaming.clone());
            let now = app.now;
            let State { landing, scroll, .. } = app.part_mut::<State>();
            let heard = landing.heard(
                payload,
                streaming.as_ref(),
                now,
                |id, _| scroll.spot(id).is_some(),
                |_| false,
                tx,
            );
            if let Some((name, id)) = heard.landed {
                app.part_mut::<Reading>().renamed(&name, &id);
            }
        }
        if on_screen(app).is_some() {
            tail::hold_cards(app);
        }
    }

    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        let id = on_screen(app);
        chat::keep_earlier(app, id.as_deref());
        if id.is_none() || (app.nav.page, app.nav.view) != (Page::Task, View::Chat) {
            seek::stop(app);
        }
        let Some(id) = id else { return false };
        scroll::follow_sent(app, &id, tx);
        scroll::fill(app, &id);
        chat::settle_unread(app, &id) | seek::go_on(app, &id, tx)
    }
}

/// The session on screen, where it is a bot's chat.
fn on_screen(app: &App) -> Option<String> {
    let id = app.nav.session.as_deref()?;
    chat::bot_of(app, id).map(|_| id.to_string())
}

#[cfg(test)]
mod landing_tests;
