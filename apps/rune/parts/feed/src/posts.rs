//! What makes a post. A first version, apart from the drawing and the reads so
//! that it can change on its own.

use std::collections::BTreeMap;

use ui_base::store::time::millis;

/// All that is known of one chat the reader may hear from.
#[derive(Clone, Debug, Default)]
pub struct Chat<'a> {
    /// A bot's own task, whose reports are the bot's to pass on.
    pub hidden: bool,
    pub unread: bool,
    /// Its open cards: the request, and when it was asked.
    pub asks: Vec<(&'a str, &'a str)>,
    pub questions: Vec<Question<'a>>,
    /// The last message of each turn that ended and is not read, with when.
    pub said: Vec<(&'a str, &'a str)>,
}

/// A question left for the reader with no card to answer it on.
#[derive(Clone, Copy, Debug)]
pub struct Question<'a> {
    pub id: &'a str,
    /// The message it was asked in. None until its turn ends.
    pub event: Option<&'a str>,
    /// That message is its chat's latest, or its turn still runs.
    pub in_view: bool,
    pub asked_at: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Post {
    /// The same for as long as it is the same post.
    pub key: String,
    /// Which of the chats it is from.
    pub chat: usize,
    pub at: i64,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// An open card, by its request.
    Ask(String),
    /// A message, by its event, and the open questions in it.
    Said {
        event: Option<String>,
        questions: Vec<String>,
    },
}

/// The key of a question whose message is not known.
pub fn question_key(id: &str) -> String {
    format!("question/{id}")
}

/// Every post there is, newest first.
///
/// A card is one until it is answered, and a question until it is answered or put
/// away. A turn's last message is
/// one while its chat is unread, and one with a question in it is that one post.
/// Of a hidden task only the cards are, as only those reach the chat it is of.
pub fn posts(chats: &[Chat]) -> Vec<Post> {
    let mut all = Vec::new();
    for (chat, of) in chats.iter().enumerate() {
        all.extend(of.asks.iter().map(|(request, at)| Post {
            key: format!("ask/{request}"),
            chat,
            at: millis(at),
            what: What::Ask(request.to_string()),
        }));
        let mut messages: BTreeMap<&str, (i64, Vec<String>)> = BTreeMap::new();
        if of.unread && !of.hidden {
            messages.extend(of.said.iter().map(|(event, at)| (*event, (millis(at), Vec::new()))));
        }
        for question in of.questions.iter().filter(|_| !of.hidden) {
            let at = millis(question.asked_at);
            match question.event {
                Some(event) => messages
                    .entry(event)
                    .or_insert((at, Vec::new()))
                    .1
                    .push(question.id.into()),
                // Its agent has not said it yet.
                None if question.in_view => {}
                None => all.push(Post {
                    key: question_key(question.id),
                    chat,
                    at,
                    what: What::Said {
                        event: None,
                        questions: vec![question.id.into()],
                    },
                }),
            }
        }
        all.extend(messages.into_iter().map(|(event, (at, questions))| Post {
            key: format!("message/{event}"),
            chat,
            at,
            what: What::Said {
                event: Some(event.into()),
                questions,
            },
        }));
    }
    all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.key.cmp(&a.key)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(chats: &[Chat]) -> Vec<String> {
        posts(chats).into_iter().map(|p| p.key).collect()
    }

    fn question<'a>(id: &'a str, event: Option<&'a str>, in_view: bool) -> Question<'a> {
        Question {
            id,
            event,
            in_view,
            asked_at: "2026-01-01T09:00:00Z",
        }
    }

    const EIGHT: &str = "2026-01-01T08:00:00Z";
    const NINE: &str = "2026-01-01T09:00:00Z";
    const TEN: &str = "2026-01-01T10:00:00Z";

    #[test]
    fn a_turns_last_message_is_a_post_only_while_its_chat_is_unread() {
        let mut chat = Chat {
            unread: true,
            said: vec![("done", NINE)],
            ..Chat::default()
        };
        assert_eq!(keys(std::slice::from_ref(&chat)), ["message/done"]);
        chat.unread = false;
        assert!(keys(&[chat]).is_empty());
    }

    #[test]
    fn a_card_is_a_post_read_or_not() {
        let chat = Chat {
            asks: vec![("req", NINE)],
            ..Chat::default()
        };
        let all = posts(&[chat]);
        assert_eq!(all[0].what, What::Ask("req".into()));
        assert_eq!(all[0].key, "ask/req");
    }

    #[test]
    fn a_bots_hidden_task_posts_its_cards_and_never_its_reports() {
        let chat = Chat {
            questions: vec![question("q", Some("report"), false)],
            hidden: true,
            unread: true,
            asks: vec![("req", EIGHT)],
            said: vec![("report", NINE)],
        };
        assert_eq!(keys(&[chat]), ["ask/req"]);
    }

    #[test]
    fn a_question_stays_until_it_is_answered() {
        let chat = |questions| Chat {
            questions,
            ..Chat::default()
        };
        // In its chat's latest message, on the "Waiting on you" card, and in no message.
        assert_eq!(keys(&[chat(vec![question("q", Some("m"), true)])]), ["message/m"]);
        assert_eq!(keys(&[chat(vec![question("q", Some("m"), false)])]), ["message/m"]);
        assert_eq!(keys(&[chat(vec![question("q", None, false)])]), ["question/q"]);
        assert!(keys(&[chat(vec![])]).is_empty());
    }

    #[test]
    fn one_filed_while_its_turn_runs_waits_for_the_message() {
        let chat = Chat {
            questions: vec![question("q", None, true)],
            ..Chat::default()
        };
        assert!(keys(&[chat]).is_empty());
    }

    #[test]
    fn a_finished_message_with_questions_in_it_is_one_post_and_outlives_being_read() {
        let mut chat = Chat {
            unread: true,
            said: vec![("m", TEN)],
            questions: vec![question("a", Some("m"), true), question("b", Some("m"), true)],
            ..Chat::default()
        };
        let what = What::Said {
            event: Some("m".into()),
            questions: vec!["a".into(), "b".into()],
        };
        let all = posts(std::slice::from_ref(&chat));
        assert_eq!((all.len(), &all[0].what, all[0].at), (1, &what, millis(TEN)));
        chat.unread = false;
        assert_eq!(posts(&[chat])[0].what, what);
    }

    #[test]
    fn the_newest_is_first_whoever_it_is_from() {
        let old = Chat {
            asks: vec![("old", EIGHT)],
            unread: true,
            said: vec![("new", TEN)],
            ..Chat::default()
        };
        let other = Chat {
            asks: vec![("middle", NINE)],
            ..Chat::default()
        };
        assert_eq!(keys(&[old, other]), ["message/new", "ask/middle", "ask/old"]);
    }
}
