//! The chat: what was asked, what was said, and what is being said now
//! (`components/chat/Transcript.tsx`).
//!
//! A flat first version: every row, in order, paged and stuck to the bottom.
//! Folds, bubbles' own marks, thoughts, queued prompts and the waiting
//! words are still to do (PARTS.md, "transcript").

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

use rune::{El, GrowthSpec, ScrollSpec, col, memo, row, text};
use ui_base::dray_core::events::{AgentEventPayload as P, BlockType};
use ui_base::store::Load;
use ui_base::theme::Theme;
use ui_base::{App, Part, Place, View, faces, kit, shell::COLUMN, type_};
use ui_turns::{Event, Item, Transcript as Turns, draws_failure, secret_card, tools};

pub struct Transcript;

/// One line of the list: where to find it in the transcript.
#[derive(Clone, Copy)]
enum Row {
    Prompt(usize),
    Work(usize, usize),
    Card(usize, usize),
    Failed(usize),
}

/// The list last worked out, for the transcript it came from.
#[derive(Default)]
struct State {
    rows: RefCell<Option<Rows>>,
}

type Rows = (Rc<Turns>, Rc<Vec<Row>>);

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

/// Every row the transcript draws, unfolded.
fn rows(app: &App, turns: &Rc<Turns>) -> Rc<Vec<Row>> {
    let mut held = app.part::<State>().expect("made in init").rows.borrow_mut();
    if let Some((of, rows)) = &*held
        && Rc::ptr_eq(of, turns)
    {
        return rows.clone();
    }
    let mut rows = Vec::new();
    for (t, turn) in turns.turns.iter().enumerate() {
        rows.extend(turn.prompt.as_ref().map(|_| Row::Prompt(t)));
        let drawn = turn.work.iter().enumerate().filter(|(_, i)| i.draws());
        rows.extend(drawn.map(|(i, _)| Row::Work(t, i)));
        rows.extend((0..turn.cards.len()).map(|i| Row::Card(t, i)));
        if turn.completed.as_ref().is_some_and(draws_failure) {
            rows.push(Row::Failed(t));
        }
    }
    let rows = Rc::new(rows);
    *held = Some((turns.clone(), rows.clone()));
    rows
}

fn key(turns: &Turns, row: Row) -> String {
    match row {
        Row::Prompt(t) => turns.turns[t].key.clone(),
        Row::Work(t, i) => turns.turns[t].work[i].key().into(),
        Row::Card(t, i) => turns.turns[t].cards[i].id.clone(),
        Row::Failed(t) => format!("{}/failed", turns.turns[t].key),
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
    let Some(turns) = app.transcript(id) else {
        return blank();
    };
    let rows = rows(app, &turns);
    let count = rows.len();
    // Secrets asked for together share the first one's card.
    let leads = |a: &&Event| !secret_card(&turns.asks, a).is_empty();
    let asks: Rc<Vec<Event>> = Rc::new(turns.asks.iter().filter(leads).cloned().collect());
    let (keys, of) = ((turns.clone(), rows.clone(), asks.clone()), id.to_string());
    let older = id.to_string();
    // The rows, then what is live: the block being written, the wait, the open cards.
    let list = col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(
        count + 1 + asks.len(),
        80.0,
        move |_: &App, i| match keys.1.get(i) {
            Some(row) => Cow::Owned(key(&keys.0, *row)),
            None if i == count => Cow::Borrowed("live"),
            None => Cow::Owned(format!("ask/{}", keys.2[i - count - 1].id)),
        },
        move |app: &App, i| {
            let drawn = match rows.get(i) {
                Some(row) => draw(app, &of, &turns, *row),
                None if i == count => live(app, &of),
                None => app.draw(Place::Ask(&asks[i - count - 1])).unwrap_or_else(rune::el),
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

fn draw(app: &App, session: &str, turns: &Turns, drawn: Row) -> El {
    let look = app.look();
    match drawn {
        Row::Prompt(t) => turns.turns[t]
            .prompt
            .as_ref()
            .map_or_else(rune::el, |e| prompt(look, e)),
        Row::Work(t, i) => work(app, session, turns, &turns.turns[t].work[i]),
        Row::Card(t, i) => {
            let card = &turns.turns[t].cards[i];
            app.draw(Place::Row(session, card)).unwrap_or_else(rune::el)
        }
        Row::Failed(t) => {
            let why = turns.turns[t].completed.as_ref().and_then(|e| match &e.payload {
                P::TurnCompleted { final_text, .. } => final_text.clone().filter(|t| !t.trim().is_empty()),
                _ => None,
            });
            text(why.unwrap_or_else(|| "Turn failed".into()))
                .font(type_::UI)
                .color(look.c.destructive)
                .wrap()
        }
    }
}

fn prompt(look: &Theme, event: &Event) -> El {
    let P::UserMessage { text: said, .. } = &event.payload else {
        return rune::el();
    };
    let words = text(said.clone())
        .font(type_::CHAT)
        .color(look.bubble("color").unwrap_or(look.c.foreground))
        .wrap()
        .selectable(true);
    let bubble = kit::shadows(col(), look.shadow("--shadow-surface"))
        .max_w(COLUMN * 0.85)
        .px(12.0)
        .py(8.0)
        .radius(12.0)
        .fill(look.bubble("background").unwrap_or(look.c.card))
        .child(words);
    row().w_full().justify_end().child(bubble)
}

fn work(app: &App, session: &str, turns: &Turns, item: &Item) -> El {
    let look = app.look();
    let quiet = |s: String| text(s).font(type_::TOOL).color(look.c.muted_foreground).truncate();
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
    match &event.payload {
        P::UserMessage { .. } => prompt(look, event),
        // A committed reply never changes, so its Markdown is laid out once.
        P::AssistantText { text, .. } => memo(event.id.as_str(), look.version(), || {
            ui_markdown::reply(look, event.id.clone(), text.clone(), false)
        }),
        P::Reasoning { .. } => quiet("Thought".into()).font(type_::UI),
        P::ToolCallStarted {
            name,
            tool_type,
            input,
            title,
            ..
        } => app.draw(Place::Work(session, turns, item)).unwrap_or_else(|| {
            let of = title.clone().or_else(|| tools::summary(name, *tool_type, input));
            quiet(format!("{} {}", tools::label(name, pending), of.unwrap_or_default()))
        }),
        _ => app.draw(Place::Row(session, event)).unwrap_or_else(rune::el),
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
