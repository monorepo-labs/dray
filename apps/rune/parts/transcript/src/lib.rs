//! The chat: what was asked, what was said, and what is being said now
//! (`components/chat/Transcript.tsx`).
//!
//! A flat first version: every row, in order, paged and stuck to the bottom.
//! Turns, folds, bubbles' own marks, thoughts, queued prompts and the waiting
//! words are still to do (PARTS.md, "transcript").

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

use rune::{El, GrowthSpec, ScrollSpec, col, memo, row, text};
use ui_base::dray_core::events::{AgentEventPayload as P, BlockType};
use ui_base::store::{Chat, Load};
use ui_base::{App, Part, Place, View, faces, kit, shell::COLUMN, type_};
use ui_turns::Row;

pub struct Transcript;

/// The rows last worked out, for the session and version they came from.
#[derive(Default)]
struct State {
    rows: RefCell<Option<(String, u64, Rc<Vec<Row>>)>>,
}

impl Part for Transcript {
    fn id(&self) -> &'static str {
        "transcript"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::View(View::Chat, id) = place else {
            return None;
        };
        Some(chat(app, id))
    }
}

fn rows(app: &App, id: &str, chat: &Chat) -> Rc<Vec<Row>> {
    let mut held = app.part::<State>().expect("made in init").rows.borrow_mut();
    match &*held {
        Some((of, version, rows)) if of == id && *version == chat.version => rows.clone(),
        _ => {
            let rows = Rc::new(ui_turns::rows(&chat.events));
            *held = Some((id.into(), chat.version, rows.clone()));
            rows
        }
    }
}

fn chat(app: &App, id: &str) -> El {
    let look = app.look();
    let blank = || col().w_full().h_full().center();
    let Some(chat) = app.store.chats.get(id) else {
        return blank();
    };
    match &chat.load {
        Load::Loading => return blank().child(kit::spinner(16.0, look.c.muted_foreground)),
        Load::Failed(why) => return blank().child(kit::empty(look, why.clone())),
        Load::Ready => {}
    }
    let rows = rows(app, id, chat);
    let count = rows.len();
    let asks = app.store.asks_of(id).count();
    let (keys, of) = (rows.clone(), id.to_string());
    let older = id.to_string();
    // The rows, then what is live: the block being written, the wait, the open cards.
    let list = col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(
        count + 1 + asks,
        80.0,
        move |_: &App, i| match keys.get(i) {
            Some(row) => Cow::Owned(row.key().to_string()),
            None if i == count => Cow::Borrowed("live"),
            None => Cow::Owned(format!("ask/{}", i - count)),
        },
        move |app: &App, i| {
            let drawn = match rows.get(i) {
                Some(row) => draw(app, &of, row),
                None if i == count => live(app, &of),
                None => app
                    .store
                    .asks_of(&of)
                    .nth(i - count - 1)
                    .and_then(|ask| app.draw(Place::Ask(ask)))
                    .unwrap_or_else(rune::el),
            };
            column(drawn)
        },
    );
    col()
        .key(format!("chat/{id}"))
        .scroll(ScrollSpec::stick_bottom())
        .w_full()
        .h_full()
        .min_h(0.0)
        .py(18.0)
        .child(list)
        .on_near_top(800.0, move |app: &mut App, near| {
            if near {
                app.read_older(&older);
            }
        })
}

/// One row, centred in the reading column with half the gap on each side of it.
fn column(e: El) -> El {
    row()
        .w_full()
        .justify_center()
        .px(24.0)
        .py(6.0)
        .child(col().w_full().max_w(COLUMN).child(e))
}

fn draw(app: &App, session: &str, drawn: &Row) -> El {
    let look = app.look();
    let c = &look.c;
    match drawn {
        Row::Prompt(e) => {
            let P::UserMessage { text: said, .. } = &e.payload else {
                return rune::el();
            };
            let words = text(said.clone())
                .font(type_::CHAT)
                .color(look.bubble("color").unwrap_or(c.foreground))
                .wrap()
                .selectable(true);
            let bubble = kit::shadows(col(), look.shadow("--shadow-surface"))
                .max_w(COLUMN * 0.85)
                .px(12.0)
                .py(8.0)
                .radius(12.0)
                .fill(look.bubble("background").unwrap_or(c.card))
                .child(words);
            row().w_full().justify_end().child(bubble)
        }
        Row::Reply(e) => match &e.payload {
            // A committed reply never changes, so its Markdown is laid out once.
            P::AssistantText { text, .. } => memo(e.id.as_str(), look.version(), || {
                ui_markdown::reply(look, e.id.clone(), text.clone(), false)
            }),
            _ => rune::el(),
        },
        Row::Thought(_) => text("Thought").font(type_::UI).color(c.muted_foreground),
        Row::Tool(call, result) => app.draw(Place::Row(session, call, result.as_ref())).unwrap_or_else(|| {
            let P::ToolCallStarted { name, title, .. } = &call.payload else {
                return rune::el();
            };
            let line = title.clone().unwrap_or_else(|| name.clone());
            text(line).font(type_::TOOL).color(c.muted_foreground).truncate()
        }),
        Row::Other(e) => app.draw(Place::Row(session, e, None)).unwrap_or_else(rune::el),
        Row::Failed(_, why) => text(why.clone()).font(type_::UI).color(c.destructive).wrap(),
    }
}

/// The block being written now, or that the agent is thinking.
fn live(app: &App, id: &str) -> El {
    let look = app.look();
    let Some(chat) = app.store.chats.get(id) else {
        return rune::el();
    };
    match &chat.streaming {
        Some(s) if matches!(s.kind, BlockType::Text) => {
            ui_markdown::reply(look, format!("live/{id}"), s.text.clone(), true)
        }
        Some(_) => working(app),
        None if chat.waiting => working(app),
        None => rune::el(),
    }
}

fn working(app: &App) -> El {
    let look = app.look();
    let word = text("Working").font(type_::UI).color(look.c.muted_foreground);
    row().gap(8.0).items_center().child(faces::orb(look, 20.0)).child(word)
}
