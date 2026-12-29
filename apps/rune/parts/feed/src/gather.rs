//! The chats the reader may hear from, and each post as it is drawn.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use ui_base::dray_core::events::AgentEvent;
use ui_base::dray_core::questions::OpenQuestion;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::faces::Avatar;
use ui_base::format::basename;
use ui_base::store::questions::card_questions;
use ui_base::store::{one_line, request_of};
use ui_base::{App, Shown};

use crate::heard::Unread;
use crate::posts::{self, Post, What};
use crate::state;
use crate::words::{self, Words};

/// Who a post is by, and where a reply to it goes.
#[derive(Clone)]
pub struct Who {
    pub chat: String,
    pub bot: Option<String>,
    pub avatar: Option<Avatar>,
    pub name: String,
}

/// What stands beside the name.
#[derive(Clone)]
pub struct About {
    pub words: String,
    /// The bot's task it names. A project opens nothing.
    pub task: Option<String>,
}

#[derive(Clone)]
pub enum Body {
    Ask(Arc<AgentEvent>),
    Said {
        event: Option<String>,
        /// The whole message, which a reply quotes.
        whole: String,
        words: Words,
        /// The open questions in it, by id.
        questions: Vec<String>,
        /// Those of them its words leave out.
        unsaid: Vec<String>,
        media: Vec<Shown>,
    },
}

/// A post worked out from what the app knows now.
pub struct Fresh {
    pub post: Post,
    /// The session it came from: who's chat it is in, or a hidden task of theirs.
    pub session: String,
    pub who: Who,
    pub about: Option<About>,
    pub body: Body,
}

/// Moves with whatever [`posts`] reads.
pub fn basis(app: &App) -> u64 {
    let mut h = DefaultHasher::new();
    (app.store.list_version, state(app).heard.version, app.space()).hash(&mut h);
    app.store.asks.iter().for_each(|a| request_of(a).hash(&mut h));
    let servers = &app.machines.servers;
    let down = servers.list.iter().map(|s| (&s.id, servers.shown_offline(&s.id)));
    down.for_each(|down| down.hash(&mut h));
    h.finish()
}

struct Source<'a> {
    item: &'a SessionIndexItem,
    who: Who,
    /// Its own words are somebody else's to pass on.
    hidden: bool,
}

/// Every session with something for the reader, in the space that is up and on a
/// machine that is there.
fn sources(app: &App) -> Vec<Source<'_>> {
    let store = &app.store;
    let wants = |id: &str| {
        let asked = || !store.questions.of(id).is_empty() || !store.questions.in_view(id).is_empty();
        store.unread(id) || store.asks_of(id).next().is_some() || asked()
    };
    let there = |i: &&SessionIndexItem| {
        let id = i.session_id.as_str();
        !i.archived && wants(id) && app.may_announce(id) && !app.machines.servers.shown_offline(store.server_of(id))
    };
    let all = store.sessions.iter().filter(there);
    all.map(|item| Source {
        who: who(app, item),
        hidden: item.hidden || item.routine_run.is_some(),
        item,
    })
    .collect()
}

fn who(app: &App, item: &SessionIndexItem) -> Who {
    let store = &app.store;
    let bot = match item.hidden {
        true => store.bot_of(&item.session_id),
        false => store.bot_at(&item.cwd),
    };
    if let Some(bot) = bot {
        let chat = store.bot_session(bot).unwrap_or(item);
        return Who {
            chat: chat.session_id.clone(),
            bot: Some(bot.id.clone()),
            avatar: Some(Avatar::of(bot)),
            name: bot.name.clone(),
        };
    }
    let own = shown_above(app, item).unwrap_or(item);
    Who {
        chat: own.session_id.clone(),
        bot: None,
        avatar: None,
        name: one_line(&own.title),
    }
}

/// The nearest task above a hidden one that has a row of its own.
fn shown_above<'a>(app: &'a App, item: &'a SessionIndexItem) -> Option<&'a SessionIndexItem> {
    let mut at = item;
    // Bounded, so a cycle ends.
    for _ in 0..8 {
        if !at.hidden {
            return Some(at);
        }
        let parent = at.parent_session_id.as_deref().and_then(|p| app.store.session(p));
        at = parent.or_else(|| at.adopted_by.as_deref().and_then(|p| app.store.session(p)))?;
    }
    None
}

fn questions<'a>(app: &'a App, id: &str) -> Vec<(&'a OpenQuestion, bool)> {
    let asking = app.store.asking(id);
    let on_card = card_questions(app.store.questions.of(id), asking);
    let in_view = card_questions(app.store.questions.in_view(id), asking);
    let on_card = on_card.into_iter().map(|q| (q, false));
    let all = on_card.chain(in_view.into_iter().map(|q| (q, true)));
    let closed = &state(app).closed;
    all.filter(|(q, _)| !closed.contains(&q.id)).collect()
}

/// Every post there is now, newest first.
pub fn posts(app: &App) -> Vec<Fresh> {
    let heard = &state(app).heard;
    let sources = sources(app);
    let asked: Vec<_> = sources.iter().map(|s| questions(app, &s.item.session_id)).collect();
    let chats: Vec<_> = sources
        .iter()
        .zip(&asked)
        .map(|(source, asked)| {
            let id = source.item.session_id.as_str();
            posts::Chat {
                hidden: source.hidden,
                unread: app.store.unread(id),
                asks: app
                    .store
                    .asks_of(id)
                    .filter_map(|a| Some((request_of(a)?, a.ts.as_str())))
                    .collect(),
                questions: asked
                    .iter()
                    .map(|(q, in_view)| posts::Question {
                        id: &q.id,
                        event: q.event_id.as_deref(),
                        in_view: *in_view,
                        asked_at: &q.asked_at,
                    })
                    .collect(),
                said: heard.said(id).map(|s| (s.event.as_str(), s.at.as_str())).collect(),
            }
        })
        .collect();
    let all = posts::posts(&chats).into_iter();
    all.filter_map(|post| {
        let source = &sources[post.chat];
        fresh(app, source, &asked[post.chat], post)
    })
    .collect()
}

fn fresh(app: &App, source: &Source, asked: &[(&OpenQuestion, bool)], post: Post) -> Option<Fresh> {
    let Source { item, who, hidden } = source;
    let id = item.session_id.as_str();
    let heard = &state(app).heard;
    let said = match &post.what {
        What::Said { event: Some(event), .. } => heard.message(id, event),
        _ => None,
    };
    let task = |id: &str, title: &str| About {
        words: one_line(title),
        task: Some(id.into()),
    };
    let about = match (&who.bot, said.and_then(|s| s.about.as_ref())) {
        _ if *hidden => Some(task(id, &item.title)),
        (Some(_), about) => about.map(|(id, title)| task(id, title)),
        (None, _) => Some(About {
            words: basename(&item.project_path).into(),
            task: None,
        }),
    };
    let body = match &post.what {
        What::Ask(request) => {
            let ask = app.store.asks_of(id).find(|a| request_of(a) == Some(request))?;
            Body::Ask(Arc::new(ask.clone()))
        }
        What::Said { event, questions } => {
            let named = |id: &String| asked.iter().map(|(q, _)| *q).find(|q| q.id == *id);
            let open: Vec<&OpenQuestion> = questions.iter().filter_map(named).collect();
            let context = || open.iter().find_map(|q| q.context.clone());
            let whole = said.map(|s| s.text.clone()).or_else(context).unwrap_or_default();
            let words = words::cut(&whole);
            let unsaid = open.iter().map(|q| q.text.trim());
            let unsaid = unsaid
                .filter(|q| !words::asks(&words.text, q))
                .map(String::from)
                .collect();
            Body::Said {
                event: event.clone(),
                media: ui_markdown::media(Some(&item.cwd), &whole),
                questions: questions.clone(),
                whole,
                words,
                unsaid,
            }
        }
    };
    Some(Fresh {
        session: id.into(),
        who: who.clone(),
        about,
        body,
        post,
    })
}

/// The chats with a turn nobody has read.
pub fn unread(app: &App) -> Vec<Unread> {
    let sources = sources(app).into_iter();
    sources
        .filter(|s| !s.hidden && app.store.unread(&s.item.session_id))
        .map(|s| Unread {
            id: s.item.session_id.clone(),
            modified: s.item.modified.clone(),
            bot: s.who.bot.is_some(),
        })
        .collect()
}
