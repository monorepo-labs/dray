//! What the reader's presses on a post do. Each shows at once, and is taken
//! back, with why, where it never landed.

use rune::Tx;
use ui_base::dray_core::analytics::FeedCount;
use ui_base::dray_core::events::{AgentEventPayload as P, ReplyRef};
use ui_base::store::request_of;
use ui_base::{Action, App, error_text, json};

use crate::gather::Body;
use crate::items::{self, Item, find};
use crate::{State, count, reply, state};

/// The reaction a like is, as in a bot's chat.
const LIKE: &str = "👍";

/// Notes that the reader has dealt with a post, or that they have not after all.
fn deal(app: &mut App, key: &str, through: bool) {
    let Some(item) = find(app, key) else { return };
    item.done = through;
    if !through {
        item.stop_timer();
    }
    let Body::Said { event: Some(event), .. } = &item.body else {
        return;
    };
    let (session, event) = (item.session.clone(), event.clone());
    app.part_mut::<State>().heard.deal(&session, &event, through);
}

/// Reads the chat of a message dealt with here, once nothing of it is left.
fn read_chat(app: &mut App, session: &str) {
    if state(app).heard.said(session).next().is_none() {
        app.chats(|store| store.read_through(session));
    }
}

/// Likes a post: a reaction to a bot's message, and a message of its own to a task.
pub fn like(app: &mut App, key: &str, tx: &mut Tx) {
    let Some(item) = find(app, key).filter(|i| i.finished() && !i.mine.liked) else {
        return;
    };
    item.mine.liked = true;
    item.mine.error = None;
    let (session, chat, bot) = (item.session.clone(), item.who.chat.clone(), item.who.bot.is_some());
    let Body::Said {
        event: Some(event),
        whole,
        ..
    } = &item.body
    else {
        return;
    };
    let (event, whole) = (event.clone(), whole.clone());
    deal(app, key, true);
    items::start_timer(app, key);
    let key = key.to_string();
    if bot {
        let args = json!({ "sessionId": session, "messageId": event, "emoji": LIKE });
        app.call("react_to_message", args, move |app, reply, _| {
            let said = reply.map(drop).map_err(|e| error_text(&e));
            liked(app, &key, &session, said);
        });
        return;
    }
    let to = ReplyRef {
        event_id: Some(event),
        text: whole,
        ..ReplyRef::default()
    };
    write(app, &chat, LIKE.into(), to, tx, move |app, said, _| {
        liked(app, &key, &session, said);
    });
}

fn liked(app: &mut App, key: &str, session: &str, landed: Result<(), String>) {
    let Err(why) = landed else {
        count(app, FeedCount::Liked);
        return read_chat(app, session);
    };
    let Some(item) = find(app, key) else { return };
    item.mine.liked = false;
    item.mine.error = Some(why);
    if item.mine.said.is_empty() {
        deal(app, key, false);
    }
}

/// Clears a post, puts away the questions in it and reads its chat. No agent is
/// told.
pub fn mark_read(app: &mut App, key: &str, tx: &mut Tx) {
    let Some(item) = find(app, key) else { return };
    let Body::Said { event, questions, .. } = &item.body else {
        return;
    };
    let post = Cleared {
        key: key.into(),
        session: item.session.clone(),
        event: event.clone(),
    };
    let questions = questions.clone();
    deal(app, key, true);
    items::leave(app, key, tx);
    app.part_mut::<State>().closed.extend(questions.iter().cloned());
    close(app, post, questions);
}

/// A post on its way out, as it may have to come back.
struct Cleared {
    key: String,
    session: String,
    event: Option<String>,
}

/// Puts the questions away one after another, then reads the chat. The first that
/// stays open brings the post back with those that are left.
fn close(app: &mut App, post: Cleared, mut left: Vec<String>) {
    let Some(id) = left.pop() else {
        count(app, FeedCount::MarkedRead);
        return read_chat(app, &post.session);
    };
    let args = json!({ "sessionId": post.session, "id": id });
    app.call("dismiss_question", args, move |app, reply, tx| {
        let Err(e) = reply else {
            return close(app, post, left);
        };
        if !app.feed_on() {
            return;
        }
        deal(app, &post.key, false);
        let state = app.part_mut::<State>();
        state.closed.retain(|q| *q != id && !left.contains(q));
        // The post may have gone already, and `deal` with it.
        if let Some(event) = &post.event {
            state.heard.deal(&post.session, event, false);
        }
        items::come_back(app, &id, error_text(&e), tx);
    });
}

/// What a reply to `item` says it is about.
fn about(app: &App, item: &Item) -> ReplyRef {
    match &item.body {
        Body::Said {
            event,
            whole,
            questions,
            unsaid,
            ..
        } => ReplyRef {
            event_id: event.clone(),
            text: match whole.is_empty() {
                true => unsaid.join("\n"),
                false => whole.clone(),
            },
            // With several the server closes all of that message's.
            question_id: Some(questions).filter(|q| q.len() == 1).map(|q| q[0].clone()),
            ..ReplyRef::default()
        },
        Body::Ask(ask) => {
            let hidden = item.session != item.who.chat;
            let title = app.store.session(&item.session).map(|s| s.title.clone());
            ReplyRef {
                text: match title.filter(|_| hidden) {
                    Some(title) => title,
                    None => asked(&ask.payload),
                },
                task_id: hidden.then(|| item.session.clone()),
                ..ReplyRef::default()
            }
        }
    }
}

fn asked(ask: &P) -> String {
    match ask {
        P::PermissionRequested {
            description, tool_name, ..
        } => description.clone().unwrap_or_else(|| tool_name.clone()),
        P::QuestionsAsked { questions, .. } => questions
            .iter()
            .map(|q| q.question.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Sends what is written under a post. To a question left in a message it is
/// the answer; to a card it is only a message, and the card stays.
pub fn say(app: &mut App, key: &str, tx: &mut Tx) {
    let Some(item) = state(app).items.iter().find(|i| i.post.key == key) else {
        return;
    };
    let to = about(app, item);
    let chat = item.who.chat.clone();
    let Some(item) = find(app, key).filter(|i| i.drafted()) else {
        return;
    };
    let Some(editor) = &mut item.mine.editor else { return };
    let words = editor.value().trim().to_string();
    editor.write("");
    item.mine.said.push(words.clone());
    item.mine.replying = false;
    item.mine.error = None;
    let (session, card) = (item.session.clone(), matches!(item.body, Body::Ask(_)));
    let what = match item.asks_words() {
        true => FeedCount::Answered,
        false => FeedCount::Replied,
    };
    if !card {
        deal(app, key, true);
        items::start_timer(app, key);
    }
    let (key, to_chat) = (key.to_string(), chat.clone());
    write(app, &chat, words.clone(), to, tx, move |app, landed, tx| match landed {
        Ok(()) => {
            count(app, what);
            if !card {
                read_chat(app, &session);
            }
        }
        Err(why) => give_back(app, &key, to_chat, words, why, tx),
    });
    items::sweep(app, tx);
}

/// Puts words that never arrived back in their box, ahead of any written since.
fn give_back(app: &mut App, key: &str, chat: String, words: String, why: String, tx: &mut Tx) {
    let Some(item) = find(app, key) else {
        // Its post has gone, but its chat has a box of its own.
        let composer = Some(chat);
        app.act(Action::AppendDraft { composer, text: words }, tx);
        app.store.say(why);
        return;
    };
    let mine = &mut item.mine;
    if let Some(at) = mine.said.iter().rposition(|s| *s == words) {
        mine.said.remove(at);
    }
    mine.error = Some(why);
    let dealt = mine.liked || !mine.said.is_empty();
    let editor = mine.editor.get_or_insert_with(reply::editor);
    let since = editor.value().trim().to_string();
    editor.write(match since.is_empty() {
        true => words,
        false => format!("{words}\n{since}"),
    });
    (mine.replying, mine.focused) = (true, false);
    item.stop_timer();
    if !matches!(item.body, Body::Ask(_)) {
        deal(app, key, dealt);
    }
}

fn write(
    app: &mut App,
    chat: &str,
    words: String,
    to: ReplyRef,
    tx: &mut Tx,
    land: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    match app.store.session(chat).cloned() {
        Some(task) => app.reply_to_task(&task, words, to, tx, land),
        None => land(app, Err("Session not found.".into()), tx),
    }
}

/// The reader answered a card in its post, or that answer never landed. What was
/// half written under it goes to its chat's own box, as the post has none now.
pub fn answered(app: &mut App, request: &str, said: Result<String, String>, tx: &mut Tx) {
    let items = &mut app.part_mut::<State>().items;
    let ours = |i: &&mut Item| matches!(&i.body, Body::Ask(ask) if request_of(ask) == Some(request));
    let Some(item) = items.iter_mut().find(ours) else {
        return;
    };
    let key = item.post.key.clone();
    match said {
        Ok(said) => {
            item.mine.answer = Some(said);
            item.mine.error = None;
            item.done = true;
            item.mine.replying = false;
            let (chat, unsent) = (item.who.chat.clone(), item.take_draft());
            items::start_timer(app, &key);
            if let Some(text) = unsent {
                let composer = Some(chat);
                app.act(Action::AppendDraft { composer, text }, tx);
            }
        }
        Err(why) => {
            item.mine.answer = None;
            item.mine.error = Some(why);
            item.done = false;
            item.stop_timer();
            // The card may be back already, and then nothing else says so.
            app.part_mut::<State>().basis = None;
        }
    }
}
