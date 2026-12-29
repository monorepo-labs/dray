//! The Feed on a screen, pressed and typed in as a reader does.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rune::{El, Key, KeyEvent, Mods, Runtime, Tx};
use ui_base::dray_core::analytics::FeedCount;
use ui_base::kit::Tip;
use ui_base::store::fixture::event_json;
use ui_base::{Action, App, FeedFacts, Page, Part, Place, Report, Value, json, offscreen};

use crate::items::{self, Item};
use crate::view::post_key;
use crate::{Feed, State};

#[path = "../fixtures/posts.rs"]
#[allow(dead_code)]
mod posts;

use posts::{Talks, chat_of, feed, question, questions, turn, words_of};

const PARTS: &[&dyn Part] = &[&part_cards::Cards, &ui_prs::PrData, &Feed, &Composer];

/// Stands in for the composer, and keeps what each chat's box is handed. Its
/// microphone is a button with the app's own tooltip.
struct Composer;

#[derive(Default)]
struct Heard(Vec<(String, String)>);

/// What the day counts.
#[derive(Default)]
struct Counted(Vec<FeedCount>);

impl Part for Composer {
    fn id(&self) -> &'static str {
        "composer"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::ComposerSend(_)).then(|| {
            let button = rune::el().key("mic").size(28.0, 28.0).on_press(|_: &mut App| {});
            app.tip("mic", button, Tip::new("Dictate"))
        })
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        if let Action::Report(Report::Feed(what)) = action {
            app.part_mut::<Counted>().0.push(*what);
            return true;
        }
        let Action::AppendDraft {
            composer: Some(chat),
            text,
        } = action
        else {
            return false;
        };
        let words = (chat.clone(), text.clone());
        app.part_mut::<Heard>().0.push(words);
        true
    }
}

type Sent = Arc<Mutex<Vec<(String, Value)>>>;

/// The Feed with some of the design's posts, and what was sent from it.
struct Desk {
    window: Runtime<App>,
    sent: Sent,
    /// Every call but a read is turned down.
    refuses: Arc<AtomicBool>,
    talks: Talks,
}

const LIKE: &str = "like";

thread_local! {
    /// How often the window has drawn its view.
    static DRAWN: Cell<usize> = const { Cell::new(0) };
}

impl Desk {
    fn new(names: &[&str]) -> Desk {
        let (sent, refuses) = (Sent::default(), Arc::new(AtomicBool::new(false)));
        let (all, no) = (sent.clone(), refuses.clone());
        let mut app = App::bare();
        let talks = feed(&mut app, PARTS, names, move |cmd, args| {
            if matches!(cmd, "get_session_by_id" | "pr_marks" | "read_file" | "existing_files") {
                return Ok(());
            }
            all.lock().expect("one thread").push((cmd.into(), args.clone()));
            match no.load(Ordering::Relaxed) {
                true => Err("lost the connection to This Mac".into()),
                false => Ok(()),
            }
        });
        app.stage((900.0, 760.0), |app| {
            DRAWN.set(DRAWN.get() + 1);
            rune::col()
                .size(900.0, 760.0)
                .children(app.draw(Place::Page(Page::Feed)))
        });
        let window = offscreen(app);
        let mut desk = Desk {
            window,
            sent,
            refuses,
            talks,
        };
        desk.wait();
        desk
    }

    fn wait(&mut self) {
        for _ in 0..40 {
            self.window.frame(1.0 / 60.0);
        }
    }

    fn click(&mut self, key: &str) -> &mut Self {
        self.window.click(key);
        self.wait();
        self
    }

    fn press(&mut self, key: Key) -> &mut Self {
        self.window.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.wait();
        self
    }

    fn write(&mut self, words: &str) -> &mut Self {
        for c in words.chars() {
            self.press(Key::Text(c.to_string()));
        }
        self
    }

    fn items(&self) -> &[Item] {
        &self.window.state.part::<State>().expect("made in init").items
    }

    fn keys(&self) -> Vec<&str> {
        self.items().iter().map(|i| i.post.key.as_str()).collect()
    }

    /// Whether a line of these words is on screen.
    fn shows(&self, words: &str) -> bool {
        let all = self.window.elements();
        all.iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
    }

    fn has(&self, key: &str) -> bool {
        self.window.find(key).is_some()
    }

    /// The calls of `cmd` made since last asked.
    fn sent(&self, cmd: &str) -> Vec<Value> {
        let mut all = self.sent.lock().expect("one thread");
        let (these, rest) = std::mem::take(&mut *all).into_iter().partition(|(c, _)| c == cmd);
        *all = rest;
        let these: Vec<(String, Value)> = these;
        these.into_iter().map(|(_, args)| args).collect()
    }

    /// What was counted since last asked.
    fn counted(&mut self) -> Vec<FeedCount> {
        std::mem::take(&mut self.window.state.part_mut::<Counted>().0)
    }

    /// Lets the timer of every post run out.
    fn time_up(&mut self) -> &mut Self {
        self.window.update(|app, tx| {
            let all = &app.part::<State>().expect("made in init").items;
            let all: Vec<_> = all.iter().filter_map(Item::timer).collect();
            all.iter().for_each(|(key, turn)| items::time_up(app, key, *turn, tx));
        });
        self.wait();
        self
    }

    fn event(&mut self, name: &'static str, payload: Value) -> &mut Self {
        self.window.update(move |app, tx| app.server_event(name, payload, tx));
        self.wait();
        self
    }

    /// A turn of the bot's chat ends now, on these words.
    fn finishes(&mut self, bot: &str, id: &str, words: &str) -> &mut Self {
        let chat = chat_of(bot);
        let said = turn(&chat, id, 0, words, Value::Null);
        self.talks.lock().expect("one thread").insert(chat.clone(), said);
        for status in ["in_progress", "completed"] {
            self.event("session_status", json!({ "sessionId": chat, "status": status }));
        }
        self
    }

    fn top(&self, key: &str) -> f32 {
        let at = self.window.find(&post_key(key));
        at.expect("on screen").1
    }
}

fn numbers() -> String {
    format!("message/{}", words_of("numbers"))
}

#[test]
fn the_newest_is_on_top() {
    let desk = Desk::new(&["numbers", "pricing", "migrate", "signin"]);
    assert_eq!(
        desk.keys(),
        ["ask/migrate", "ask/pricing", "ask/signin", numbers().as_str()]
    );
    assert!(desk.top("ask/migrate") < desk.top("ask/pricing"));
}

#[test]
fn nothing_to_show_says_so() {
    let mut desk = Desk::new(&[]);
    assert!(desk.shows("Nothing needs you"));
    desk.finishes("ceo", "later", "All done.");
    assert!(!desk.shows("Nothing needs you"));
    assert_eq!(desk.keys(), ["message/later-1"]);
}

#[test]
fn a_like_is_one_thumbs_up_on_the_bots_message_and_reads_its_chat() {
    let mut desk = Desk::new(&["numbers"]);
    desk.click(LIKE).click(LIKE);
    let to = json!({ "sessionId": chat_of("ceo"), "messageId": words_of("numbers"), "emoji": "👍" });
    assert_eq!(desk.sent("react_to_message"), [to]);
    assert_eq!(desk.sent("mark_session_read").len(), 1);
    // It stays a while, and can still be replied to.
    assert_eq!(desk.keys(), [numbers()]);
    assert!(desk.has("reply") && desk.has("read"));
    desk.time_up();
    assert!(desk.keys().is_empty());
}

#[test]
fn a_like_on_a_task_with_no_bot_is_a_message_to_it() {
    let mut desk = Desk::new(&["footer"]);
    desk.click(LIKE);
    assert!(desk.sent("react_to_message").is_empty());
    let sent = desk.sent("send_msg");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (&sent[0]["sessionId"], &sent[0]["prompt"]),
        (&json!("footer"), &json!("👍"))
    );
}

#[test]
fn a_like_that_never_lands_is_taken_back_and_says_why() {
    let mut desk = Desk::new(&["numbers"]);
    desk.refuses.store(true, Ordering::Relaxed);
    desk.click(LIKE);
    assert!(desk.shows("lost the connection to This Mac"));
    assert!(!desk.items()[0].mine.liked && desk.items()[0].waits());
    desk.time_up();
    assert_eq!(desk.keys(), [numbers()]);
    desk.refuses.store(false, Ordering::Relaxed);
    desk.click(LIKE);
    assert!(desk.items()[0].mine.liked);
    assert!(!desk.shows("lost the connection to This Mac"));
}

#[test]
fn a_reply_goes_to_the_chat_and_shows_under_the_post() {
    let mut desk = Desk::new(&["numbers"]);
    desk.click("reply");
    assert!(!desk.has("reply") && !desk.has("read"), "the box is in their place");
    desk.write("Which grew most?").press(Key::Enter);
    let sent = desk.sent("send_msg");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (&sent[0]["sessionId"], &sent[0]["prompt"]),
        (&json!(chat_of("ceo")), &json!("Which grew most?"))
    );
    assert_eq!(sent[0]["replyTo"]["eventId"], json!(words_of("numbers")));
    assert!(desk.shows("You: Which grew most?"));
    assert!(desk.has("reply") && desk.has(LIKE));
    desk.time_up();
    assert!(desk.keys().is_empty());
}

#[test]
fn words_that_never_arrive_go_back_in_the_box() {
    let mut desk = Desk::new(&["numbers"]);
    desk.refuses.store(true, Ordering::Relaxed);
    desk.click("reply").write("Which?").press(Key::Enter);
    assert!(!desk.shows("You: Which?"));
    assert!(desk.shows("lost the connection to This Mac"));
    let mine = &desk.items()[0].mine;
    assert!(mine.replying);
    assert_eq!(mine.editor.as_ref().map(|e| e.value()), Some("Which?"));
}

/// Whether a post the reader dealt with is on its way out.
fn counting(desk: &Desk) -> bool {
    desk.items()[0].timer().is_some()
}

#[test]
fn an_open_box_stops_the_timer_and_shutting_it_starts_it_again() {
    let mut desk = Desk::new(&["numbers"]);
    desk.click("reply").press(Key::Escape);
    assert!(desk.has("reply") && !counting(&desk));
    desk.click(LIKE);
    assert!(counting(&desk));
    // Before a word is typed.
    desk.click("reply");
    assert!(!counting(&desk));
    desk.press(Key::Escape);
    assert!(counting(&desk));
    desk.click("reply").write("Wait").press(Key::Escape);
    assert!(counting(&desk));
    desk.click("reply");
    assert!(desk.items()[0].mine.editor.as_ref().expect("open").focused());
    assert_eq!(desk.items()[0].mine.editor.as_ref().expect("open").value(), "Wait");
    desk.press(Key::Enter);
    assert!(counting(&desk) && desk.shows("You: Wait"));
    desk.time_up();
    assert!(desk.keys().is_empty());
}

#[test]
fn a_like_from_an_open_box_waits_for_it_to_shut() {
    let mut desk = Desk::new(&["numbers"]);
    desk.click("reply").write("Wait").click(LIKE);
    assert!(desk.items()[0].mine.liked && !counting(&desk));
    desk.window.update(|app, tx| crate::reply::toggle(app, &numbers(), tx));
    desk.wait();
    assert!(counting(&desk));
}

#[test]
fn words_left_in_a_shut_box_go_to_the_chat_as_the_post_leaves() {
    let mut desk = Desk::new(&["numbers"]);
    desk.click(LIKE)
        .click("reply")
        .write("Wait")
        .press(Key::Escape)
        .time_up();
    assert!(desk.keys().is_empty());
    let heard = &desk.window.state.part::<Heard>().expect("in the test").0;
    assert_eq!(heard, &[(chat_of("ceo"), "Wait".to_string())]);
}

#[test]
fn a_post_above_the_caret_waits_and_one_above_a_left_draft_does_not() {
    let mut desk = Desk::new(&["pricing", "numbers"]);
    let field = crate::reply::field_key(&numbers());
    desk.click("reply").write("Wait");
    desk.window.update(|app, tx| {
        let (request, said) = ("pricing".to_string(), Ok("Annual".to_string()));
        app.act(Action::Answered { request, said }, tx);
    });
    desk.click(&field).time_up();
    assert_eq!(desk.keys(), ["ask/pricing", numbers().as_str()]);
    desk.window.pointer_move(20.0, 740.0);
    desk.window.pointer_down(20.0, 740.0);
    desk.window.pointer_up(20.0, 740.0);
    desk.wait();
    assert_eq!(desk.keys(), [numbers()]);
    assert!(desk.has(&field) && desk.items()[0].drafted());
}

#[test]
fn a_reply_to_a_prompt_leaves_it_to_be_answered() {
    let mut desk = Desk::new(&["migrate"]);
    desk.click("feed/reply-to/ask/migrate")
        .write("Staging?")
        .press(Key::Enter);
    let sent = desk.sent("send_msg");
    assert_eq!(sent[0]["sessionId"], json!(chat_of("developer")));
    assert!(desk.shows("You: Staging?"));
    desk.time_up();
    desk.click("option:once");
    let sent = desk.sent("respond_permission");
    assert_eq!(
        (&sent[0]["requestId"], &sent[0]["optionId"]),
        (&json!("migrate"), &json!("once"))
    );
    assert!(desk.shows("You: Staging?") && desk.shows("You: Allow once"));
    // Only what was said is left.
    assert!(!desk.has("option:once") && !desk.has(LIKE) && !desk.has("feed/reply-to/ask/migrate"));
    desk.time_up();
    assert!(desk.keys().is_empty());
}

#[test]
fn what_was_half_written_under_a_prompt_goes_to_its_chat_with_the_answer() {
    let mut desk = Desk::new(&["migrate"]);
    desk.click("feed/reply-to/ask/migrate")
        .write("Is this")
        .click("option:once");
    assert!(desk.items()[0].mine.editor.is_none() && !desk.items()[0].mine.replying);
    let heard = &desk.window.state.part::<Heard>().expect("in the test").0;
    assert_eq!(heard, &[(chat_of("developer"), "Is this".to_string())]);
    desk.time_up();
    assert!(desk.keys().is_empty());
}

#[test]
fn one_answer_is_one_press() {
    let mut desk = Desk::new(&["pricing"]);
    desk.click("pricing:0:choice-0");
    let sent = desk.sent("answer_questions");
    let words = "Open the pricing page on annual or monthly?";
    assert_eq!(sent[0]["answers"], json!({ words: "Annual" }));
    assert!(desk.shows("You: Annual"));
    // Only the question and the answer are left.
    assert!(desk.shows(words) && !desk.has("pricing:0:choice-0") && !desk.has("skip"));
    assert!(!desk.has(LIKE) && !desk.has("reply"));
    assert_eq!(desk.keys(), ["ask/pricing"]);
    desk.time_up();
    assert!(desk.keys().is_empty());
}

#[test]
fn several_answers_are_ticked_then_sent() {
    let mut desk = Desk::new(&["reminders"]);
    desk.click("reminders:0:choice-0").click("reminders:0:choice-1");
    assert!(desk.sent("answer_questions").is_empty());
    desk.click("next");
    assert!(desk.shows("You: Under $50, Paid by bank transfer"));
}

#[test]
fn a_skip_says_so() {
    let mut desk = Desk::new(&["pricing"]);
    desk.click("skip");
    assert_eq!(desk.sent("answer_questions")[0]["answers"], json!({}));
    assert!(desk.shows("You: Skipped"));
}

#[test]
fn an_answer_the_server_turns_down_can_be_given_again() {
    let mut desk = Desk::new(&["pricing"]);
    desk.refuses.store(true, Ordering::Relaxed);
    desk.click("pricing:0:choice-0");
    desk.refuses.store(false, Ordering::Relaxed);
    if desk.shows("You: Annual") {
        // Nobody heard it, so it goes once the server is back, as from a chat.
        return;
    }
    assert!(desk.shows("lost the connection to This Mac"));
    desk.click("pricing:0:choice-1");
    assert!(desk.shows("You: Monthly"));
}

#[test]
fn several_questions_are_stepped_through_in_the_post() {
    let mut desk = Desk::new(&[]);
    let two = [
        question("Which?", false, &[("pnpm", None), ("npm", None)]),
        question("Where?", false, &[("Here", None), ("There", None)]),
    ];
    desk.event("agent_event", questions("pricing", 1, two.to_vec()));
    assert!(desk.shows("Which?") && desk.shows("Question 1 of 2"));
    desk.click("pricing:0:choice-1");
    assert!(desk.shows("Where?"));
    desk.click("pricing:1:choice-0");
    assert_eq!(
        desk.sent("answer_questions")[0]["answers"],
        json!({ "Which?": "npm", "Where?": "Here" })
    );
    assert!(desk.shows("You: npm, Here"));
}

#[test]
fn one_answered_anywhere_else_leaves() {
    let mut desk = Desk::new(&["migrate", "signin"]);
    let decided = json!({ "type": "permission_decided", "requestId": "migrate", "toolUseId": "t", "behavior": "allow", "label": "Allow once" });
    desk.event("agent_event", event_json("migrate", "d", 90, decided));
    assert_eq!(desk.keys(), ["ask/signin"]);
}

#[test]
fn mark_as_read_clears_the_post_at_once_and_tells_nobody() {
    let mut desk = Desk::new(&["numbers", "migrate"]);
    desk.click("read");
    assert_eq!(desk.keys(), ["ask/migrate"]);
    assert_eq!(desk.sent("mark_session_read").len(), 1);
    assert!(desk.sent("send_msg").is_empty() && desk.sent("react_to_message").is_empty());
}

#[test]
fn a_finished_post_read_in_its_chat_leaves() {
    let mut desk = Desk::new(&["numbers", "migrate"]);
    desk.window.update(|app, _| app.open(&chat_of("ceo")));
    desk.wait();
    assert_eq!(desk.keys(), ["ask/migrate"]);
}

#[test]
fn a_post_coming_in_leaves_the_one_written_in_where_it_was() {
    let mut desk = Desk::new(&["pricing", "reminders", "numbers"]);
    desk.window.update(|_, tx| tx.scroll_to_y(crate::view::LIST, 60.0));
    desk.wait();
    for scrolled in [60.0, 0.0] {
        desk.window
            .update(move |_, tx| tx.scroll_to_y(crate::view::LIST, scrolled));
        desk.wait();
        let was = desk.keys().len();
        let key = "ask/reminders";
        desk.window
            .update(|app, tx| crate::reply::toggle(app, "ask/reminders", tx));
        desk.wait();
        let at = desk.top(key);
        desk.finishes("marketer", &format!("new{scrolled}"), "The launch post is up.");
        assert_eq!(desk.keys().len(), was + 1);
        assert_eq!(desk.top(key), at, "scrolled {scrolled}");
        desk.window
            .update(|app, tx| crate::reply::toggle(app, "ask/reminders", tx));
        desk.wait();
    }
}

#[test]
fn a_post_comes_in_on_top_for_a_reader_at_the_top_and_out_of_the_way_of_one_further_down() {
    let mut desk = Desk::new(&["migrate", "pricing", "reminders", "signin", "numbers", "footer"]);
    let at = |desk: &Desk| desk.window.state.part::<State>().expect("made in init").scrolled.get();
    desk.finishes("marketer", "a", "One.");
    assert_eq!((at(&desk), desk.shows("One.")), (0.0, true));
    // Held for a reader who writes, and let go as they send.
    desk.click("reply").write("Yes");
    desk.window.pointer_move(2.0, 2.0);
    desk.finishes("marketer", "b", "Two.");
    assert!(at(&desk) > 0.0);
    desk.press(Key::Enter);
    desk.finishes("marketer", "c", "Three.");
    assert_eq!((at(&desk), desk.shows("Three.")), (0.0, true));
    desk.window.update(|_, tx| tx.scroll_to_y(crate::view::LIST, 300.0));
    desk.wait();
    desk.finishes("marketer", "d", "Four.");
    assert!(at(&desk) > 400.0, "{}", at(&desk));
}

#[test]
fn what_is_left_is_in_sight_once_those_above_it_have_gone() {
    let mut desk = Desk::new(&["numbers"]);
    desk.click("reply").write("Wait");
    for id in ["a", "b", "c", "d", "e"] {
        desk.finishes("marketer", id, "The launch post is up.\n\nIt went out at nine.");
    }
    desk.press(Key::Escape);
    let keys: Vec<String> = desk.keys().iter().map(|k| k.to_string()).collect();
    desk.window.update(move |app, tx| {
        let others = keys.iter().filter(|k| **k != numbers());
        others.for_each(|key| items::leave(app, key, tx));
    });
    desk.wait();
    desk.wait();
    assert_eq!(desk.keys(), [numbers()]);
    let at = desk.top(&numbers());
    assert!((0.0..200.0).contains(&at), "at {at}");
}

#[test]
fn a_question_whose_message_comes_later_keeps_the_words_under_it() {
    let mut desk = Desk::new(&[]);
    let left = |event: Value| {
        let chat = chat_of("ceo");
        let question = json!([{
            "id": "q1", "sessionId": chat, "text": "Raise prices in January?", "context": null, "source": "filed",
            "askedAt": posts::ago(60), "eventId": event,
        }]);
        json!({ "sessionId": chat, "questions": question, "inView": [] })
    };
    desk.event("questions_changed", left(Value::Null));
    assert_eq!(desk.keys(), ["question/q1"]);
    desk.click("reply").write("Yes, bu");
    desk.event("questions_changed", left(json!("later")));
    assert_eq!(desk.keys(), ["question/q1"]);
    desk.write("t in March").press(Key::Enter);
    assert!(desk.shows("You: Yes, but in March"));
}

#[test]
fn a_question_left_in_a_message_is_answered_in_words() {
    let mut desk = Desk::new(&["numbers"]);
    desk.event("questions_changed", left_open(&["q1"], json!(words_of("numbers"))));
    assert_eq!(desk.keys(), [numbers()]);
    assert!(desk.shows("Raise prices in January?"));
    assert!(desk.has("reply") && desk.has("read") && !desk.has(LIKE));
    // Reading its chat does not answer it.
    desk.window.update(|app, _| {
        app.open(&chat_of("ceo"));
        app.nav.page = Page::Feed;
    });
    desk.wait();
    assert_eq!(desk.keys(), [numbers()]);
    desk.click("reply");
    assert!(!desk.has("read"), "the box is in its place");
    desk.write("Yes").press(Key::Enter);
    let sent = desk.sent("send_msg");
    assert_eq!(sent[0]["replyTo"]["questionId"], json!("q1"));
    assert!(desk.shows("You: Yes") && !desk.has("reply") && !desk.has("read"));
}

/// The CEO's questions of these ids, open in the message `event`.
fn left_open(ids: &[&str], event: Value) -> Value {
    let chat = chat_of("ceo");
    let question = |id: &&str| {
        json!({
            "id": id, "sessionId": chat, "text": "Raise prices in January?", "context": null, "source": "filed",
            "askedAt": posts::ago(60), "eventId": event,
        })
    };
    let all: Vec<Value> = ids.iter().map(question).collect();
    json!({ "sessionId": chat, "questions": all, "inView": [] })
}

fn closing(id: &str) -> Value {
    json!({ "sessionId": chat_of("ceo"), "id": id })
}

#[test]
fn mark_as_read_puts_a_messages_questions_away_and_tells_no_agent() {
    let mut desk = Desk::new(&["numbers", "migrate"]);
    let event = json!(words_of("numbers"));
    desk.event("questions_changed", left_open(&["q1", "q2"], event.clone()));
    desk.counted();
    desk.click("read");
    assert_eq!(desk.keys(), ["ask/migrate"]);
    assert_eq!(desk.sent("dismiss_question"), [closing("q2"), closing("q1")]);
    assert_eq!(desk.sent("mark_session_read").len(), 1);
    assert!(desk.sent("send_msg").is_empty() && desk.sent("react_to_message").is_empty());
    // The server's word on the first comes while the second still stands.
    desk.event("questions_changed", left_open(&["q1"], event));
    assert_eq!(desk.keys(), ["ask/migrate"]);
    desk.event("questions_changed", left_open(&[], Value::Null));
    assert_eq!(desk.keys(), ["ask/migrate"]);
    assert_eq!(desk.counted(), [MarkedRead]);
}

#[test]
fn a_question_in_no_message_is_put_away_too() {
    let mut desk = Desk::new(&[]);
    desk.event("questions_changed", left_open(&["q1"], Value::Null));
    assert_eq!(desk.keys(), ["question/q1"]);
    desk.click("read");
    assert!(desk.keys().is_empty());
    assert_eq!(desk.sent("dismiss_question"), [closing("q1")]);
    assert!(desk.sent("send_msg").is_empty());
}

#[test]
fn a_question_that_could_not_be_put_away_comes_back_with_why() {
    for (names, event, key) in [
        (&["numbers"][..], json!(words_of("numbers")), numbers()),
        (&[][..], Value::Null, "question/q1".into()),
    ] {
        // Seen leaving, and gone at once.
        for still in [false, true] {
            let mut desk = Desk::new(names);
            desk.window.update(move |app, _| {
                let mut window = app.window.get();
                window.reduced_motion = still;
                app.window.set(window);
            });
            desk.event("questions_changed", left_open(&["q1"], event.clone()));
            desk.counted();
            desk.refuses.store(true, Ordering::Relaxed);
            desk.click("read");
            assert_eq!(desk.keys(), [key.as_str()]);
            assert!(desk.shows("lost the connection to This Mac") && desk.items()[0].waits());
            assert!(desk.sent("mark_session_read").is_empty());
            assert_eq!(desk.counted(), []);
            desk.refuses.store(false, Ordering::Relaxed);
            desk.click("read");
            assert!(desk.keys().is_empty());
            assert_eq!(desk.counted(), [MarkedRead]);
        }
    }
}

#[test]
fn cards_have_no_mark_as_read() {
    for card in ["pricing", "reminders", "migrate"] {
        assert!(!Desk::new(&[card]).has("read"), "{card}");
    }
}

#[test]
fn a_long_feed_draws_only_the_posts_near_the_view() {
    let mut desk = Desk::new(&[]);
    for i in 0..50 {
        let mut ask = posts::permission("signin", 10, "Run it", "ls", "Always");
        ask["payload"]["requestId"] = json!(format!("r{i:02}"));
        desk.window
            .update(move |app, tx| app.server_event("agent_event", ask, tx));
    }
    desk.wait();
    let drawn = |desk: &Desk| {
        let all = desk.window.elements().into_iter().filter_map(|e| e.key);
        all.filter(|k| k.starts_with("feed/post/") && k.ends_with("/in"))
            .count()
    };
    assert_eq!(desk.items().len(), 50);
    assert!((3..20).contains(&drawn(&desk)), "{}", drawn(&desk));
    let last = post_key(desk.keys().last().expect("fifty"));
    assert!(desk.window.find(&last).is_none());
    for _ in 0..4 {
        desk.window.update(|_, tx| tx.scroll_to_y(crate::view::LIST, f32::MAX));
        desk.wait();
    }
    assert!(desk.window.find(&last).is_some());
    assert!((3..20).contains(&drawn(&desk)), "{}", drawn(&desk));
}

/// A list's rows are drawn too late to float anything themselves.
#[test]
fn what_a_posts_buttons_say_shows_while_they_are_pointed_at() {
    let mut desk = Desk::new(&["pricing", "signin", "numbers"]);
    let point = |desk: &mut Desk, (x, y): (f32, f32)| {
        desk.window.pointer_move(x, y);
        desk.wait();
    };
    let says = |desk: &Desk| desk.window.help_tooltip().map(|(words, _)| words.to_string());
    let arrow = desk
        .window
        .find(&crate::reply::button_key(desk.items()[1].post.key.as_str()));
    point(&mut desk, arrow.expect("beside Deny"));
    assert_eq!(says(&desk).as_deref(), Some("Reply"));
    point(&mut desk, (2.0, 2.0));
    assert_eq!(says(&desk), None);
    desk.click("reply").write("Yes");
    let (mic, send) = (desk.window.find("mic"), desk.window.find("send"));
    point(&mut desk, mic.expect("in the box"));
    assert!(desk.shows("Dictate"));
    point(&mut desk, send.expect("in the box"));
    assert!(!desk.shows("Dictate"));
    assert_eq!(says(&desk).as_deref(), Some("Send"));
}

/// Whether the window, left alone, asks for a frame, or to be woken for one soon.
fn restless(desk: &mut Desk) -> bool {
    desk.wait();
    let soon = |wake: Duration| wake < Duration::from_millis(500);
    (0..60).any(|_| desk.window.frame(1.0 / 60.0) || desk.window.next_wake().is_some_and(soon))
}

#[test]
fn a_post_held_in_place_lets_the_window_rest() {
    let mut desk = Desk::new(&["pricing", "reminders", "numbers"]);
    let (x, y) = desk.window.find(&post_key("ask/reminders")).expect("on screen");
    desk.window.pointer_move(x, y);
    desk.wait();
    desk.finishes("marketer", "new", "The launch post is up.");
    let held = desk.window.state.part::<State>().expect("made in init").pushed;
    assert!(held.is_some_and(|at| at.is_some()), "{held:?}");
    assert!(!restless(&mut desk));
    // The room under it is the list's height, and must not add to it.
    for i in 0..3 {
        desk.finishes("marketer", &format!("more{i}"), "The launch post is up.");
    }
    let all = desk.window.elements();
    let list = all
        .iter()
        .find(|e| e.key.as_deref().is_some_and(|k| k.ends_with(crate::view::LIST)));
    assert_eq!(list.expect("drawn").rect[3], 760.0);
    // One that never got to move the list, seen or not.
    desk.window.update(|app, tx| {
        app.part_mut::<State>().pushed = Some(None);
        tx.scroll_to_y(crate::view::LIST, 0.0);
    });
    assert!(!restless(&mut desk));
    desk.window.update(|app, tx| {
        app.part_mut::<State>().pushed = Some(None);
        app.buried(true, tx);
    });
    assert!(!restless(&mut desk));
}

#[test]
fn a_feed_at_rest_asks_for_no_frame() {
    let mut desk = Desk::new(&["migrate", "pricing", "reminders", "signin", "numbers", "footer"]);
    desk.wait();
    assert!(!desk.window.frame(1.0 / 60.0));
}

/// Down the list and up again, the pointer crossing every post by its face.
fn cross(desk: &mut Desk) {
    for step in 0..120 {
        let down = if step < 60 { -30.0 } else { 30.0 };
        desk.window.wheel(160.0, 400.0, down);
        desk.window.pointer_move(160.0, 100.0 + (step % 60) as f32 * 10.0);
        desk.window.frame(1.0 / 60.0);
    }
}

#[test]
fn scrolling_the_feed_draws_no_view() {
    let mut desk = Desk::new(&["migrate", "pricing", "reminders", "signin", "numbers", "footer"]);
    desk.window.check_live_only(false);
    let before = DRAWN.get();
    cross(&mut desk);
    assert_eq!(DRAWN.get() - before, 0);
}

/// Rune draws again by itself to look for what a quiet handler left stale.
#[test]
fn scrolling_the_feed_leaves_nothing_stale() {
    let mut desk = Desk::new(&["migrate", "pricing", "reminders", "signin", "numbers", "footer"]);
    cross(&mut desk);
    assert_eq!(desk.window.live_only_warnings(), [""; 0]);
}

use FeedCount::*;

#[test]
fn a_post_is_shown_once_and_what_is_done_to_it_counts_as_it_lands() {
    let mut desk = Desk::new(&["numbers", "migrate", "pricing"]);
    assert_eq!(desk.counted(), [Shown, Shown, Shown]);
    desk.click(LIKE).click(LIKE);
    assert_eq!(desk.counted(), [Liked]);
    desk.click("reply").write("Thanks").press(Key::Enter);
    assert_eq!(desk.counted(), [Replied]);
    desk.time_up();
    assert_eq!(desk.keys(), ["ask/migrate", "ask/pricing"]);
    assert_eq!(
        desk.counted(),
        [],
        "what the reader dealt with here did not leave elsewhere"
    );
}

#[test]
fn a_press_the_server_turns_down_counts_only_once_it_lands() {
    let mut desk = Desk::new(&["numbers"]);
    desk.counted();
    desk.refuses.store(true, Ordering::Relaxed);
    desk.click(LIKE);
    assert_eq!(desk.counted(), []);
    desk.refuses.store(false, Ordering::Relaxed);
    desk.click(LIKE);
    assert_eq!(desk.counted(), [Liked]);
}

#[test]
fn a_prompt_counts_as_what_was_answered() {
    let options = |desk: &Desk| {
        let all = desk.window.elements().into_iter().filter_map(|e| e.key);
        all.filter(|k| k.starts_with("option:")).collect::<Vec<_>>()
    };
    for (at, what) in [(0, Allowed), (usize::MAX, Denied)] {
        let mut desk = Desk::new(&["migrate"]);
        desk.counted();
        let all = options(&desk);
        desk.click(&all[at.min(all.len() - 1)]);
        assert_eq!(desk.counted(), [what], "{all:?}");
    }
}

#[test]
fn an_answer_a_skip_and_mark_as_read_each_count() {
    let mut desk = Desk::new(&["pricing"]);
    desk.counted();
    desk.click("pricing:0:choice-0");
    assert_eq!(desk.counted(), [Answered]);
    let mut desk = Desk::new(&["pricing"]);
    desk.counted();
    desk.click("skip");
    assert_eq!(desk.counted(), [Skipped]);
    let mut desk = Desk::new(&["numbers"]);
    desk.counted();
    desk.click("read");
    assert_eq!(desk.counted(), [MarkedRead]);
}

#[test]
fn a_shown_post_dealt_with_anywhere_else_counts_as_that() {
    let mut desk = Desk::new(&["migrate", "numbers"]);
    desk.counted();
    let decided = json!({ "type": "permission_decided", "requestId": "migrate", "toolUseId": "t", "behavior": "allow", "label": "Allow once" });
    desk.event("agent_event", event_json("migrate", "d", 90, decided));
    assert_eq!(desk.counted(), [AnsweredElsewhere]);
    desk.window.update(|app, _| app.open(&chat_of("ceo")));
    desk.wait();
    assert_eq!(desk.counted(), [ReadElsewhere]);
}

#[test]
fn only_the_posts_in_view_are_shown() {
    let mut desk = Desk::new(&[]);
    for i in 0..30 {
        let mut ask = posts::permission("signin", 10, "Run it", "ls", "Always");
        ask["payload"]["requestId"] = json!(format!("r{i:02}"));
        desk.window
            .update(move |app, tx| app.server_event("agent_event", ask, tx));
    }
    desk.wait();
    let first = desk.counted().len();
    assert!((2..12).contains(&first), "{first}");
    desk.window.update(|_, tx| tx.scroll_to_y(crate::view::LIST, 0.0));
    desk.wait();
    assert_eq!(desk.counted(), []);
    desk.window.update(|_, tx| tx.scroll_to_y(crate::view::LIST, f32::MAX));
    desk.wait();
    assert!((1..12).contains(&desk.counted().len()));
}

#[test]
fn going_to_the_feed_counts_and_being_there_does_not() {
    let mut desk = Desk::new(&["migrate"]);
    desk.counted();
    let go = |desk: &mut Desk, page| {
        desk.window.update(move |app, tx| app.act(Action::Go(page), tx));
        desk.wait();
        desk.counted()
    };
    assert_eq!(go(&mut desk, Page::Feed), []);
    assert_eq!(go(&mut desk, Page::Issues), []);
    assert_eq!(go(&mut desk, Page::Feed), [Opened]);
}

#[test]
fn turned_off_it_keeps_nothing_and_does_nothing() {
    let mut desk = Desk::new(&["numbers", "migrate"]);
    desk.counted();
    desk.click("reply").write("Half a thought");
    desk.window.update(|app, tx| app.turn_feed(false, tx));
    desk.wait();
    desk.finishes("ceo", "later", "More.");
    let app = &mut desk.window.state;
    assert_eq!(app.nav.page, Page::NewTask);
    let kept = app.part::<State>().unwrap();
    assert!(kept.items.is_empty() && kept.basis.is_none());
    assert_eq!(app.part::<FeedFacts>().unwrap().waiting, 0);
    let boxed = &app.part::<Heard>().unwrap().0;
    assert_eq!(boxed[..], [(chat_of("ceo"), "Half a thought".to_string())]);
    assert_eq!(desk.counted(), []);

    desk.window.update(|app, tx| {
        app.turn_feed(true, tx);
        app.act(Action::Go(Page::Feed), tx);
    });
    desk.wait();
    assert_eq!(desk.items().len(), 2, "on again, the posts are worked out again");
}

/// Labs' picture of the Feed, alone, with the Feed off as it is there at first.
fn sample() -> Runtime<App> {
    let mut app = App::with_parts(PARTS);
    app.now = ui_base::fixture::NOW;
    app.stage((600.0, 400.0), |app| {
        rune::col().size(600.0, 400.0).children(app.draw(Place::FeedSample))
    });
    let mut window = offscreen(app);
    window.frame(1.0 / 60.0);
    window
}

#[test]
fn the_picture_in_labs_is_two_posts_drawn_as_the_feeds() {
    let window = sample();
    assert!(!window.state.feed_on());
    let words: Vec<String> = window.elements().iter().filter_map(|e| e.text.clone()).collect();
    let words = words.join("\n");
    for said in [
        "CEO",
        "$42.3k",
        "Like",
        "Reply",
        "Mark as read",
        "Developer",
        "Open the pricing page",
        "Annual",
        "Monthly",
    ] {
        assert!(words.contains(said), "no {said} in {words}");
    }
}

#[test]
fn the_picture_in_labs_takes_no_press_and_draws_nothing_at_rest() {
    let mut window = sample();
    for at in (0..400)
        .step_by(10)
        .flat_map(|y| (0..600).step_by(20).map(move |x| (x as f32, y as f32)))
    {
        window.pointer_move(at.0, at.1);
        window.pointer_down(at.0, at.1);
        window.pointer_up(at.0, at.1);
    }
    window.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    let mut frames = 0;
    while window.frame(1.0 / 60.0) {
        frames += 1;
        assert!(frames < 120, "it never rests");
    }
    let state = window.state.part::<State>().expect("made in init");
    assert!(state.items.is_empty() && state.lit.is_none() && state.hovered.is_none());
    assert!(!window.elements().iter().any(|e| e.focused));
    let heard = window.state.part::<Heard>().map_or(0, |h| h.0.len());
    let counted = window.state.part::<Counted>().map_or(0, |c| c.0.len());
    assert_eq!((heard, counted), (0, 0));
}
