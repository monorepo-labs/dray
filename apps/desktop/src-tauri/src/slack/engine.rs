//! Between Slack and this server: a mention becomes a task or a message to a
//! bot, a later one in the thread goes to it, and what it does is told in the
//! thread. The site has already checked who wrote it and that they may use
//! this machine, and worked out what a new thread is for.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use super::api::{Api, ApiError};
use super::live::{self, Key, Live, Out, Saved, Thread, What};
use super::text::{self, Asked, Said};

/// A message for a bot waits this long for the bot to finish with somebody
/// else's, then joins the turn anyway.
const BOT_WAIT: Duration = Duration::from_secs(30 * 60);
const BOT_POLL: Duration = Duration::from_millis(500);
const POST_TRIES: u32 = 6;

/// What a new task is to run on. Whatever is unset is this machine's to pick.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Want {
    /// By name, as this machine told the site.
    pub project: Option<String>,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum To {
    Bot { bot: String },
    Task(Want),
}

/// A message somebody wrote to Dray, as the site hands it over.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Message {
    /// The site's name for the workspace and channel.
    pub place: String,
    pub thread: String,
    pub ts: String,
    /// Slack's id of who wrote it, and the name they go by in Dray.
    pub user: String,
    pub who: String,
    pub words: String,
    /// What it is for, where nothing runs in its thread yet.
    pub to: To,
    #[serde(default)]
    pub earlier: Vec<Said>,
    #[serde(default)]
    pub partial: bool,
}

impl Message {
    fn key(&self) -> Key {
        live::key(&self.place, &self.thread)
    }

    fn asked(&self) -> Asked<'_> {
        Asked { words: &self.words, who: &self.who, earlier: &self.earlier, partial: self.partial }
    }
}

/// A press on one of this machine's buttons.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Press {
    pub place: String,
    pub thread: String,
    /// The message pressed, by the site's name for it.
    pub card: String,
    pub user: String,
    pub step: usize,
    pub at: usize,
}

/// A task just started, and where, as its thread is told it.
pub struct Started {
    pub session: String,
    pub place: String,
}

/// What the engine needs of the server, so a test can stand in for it.
pub trait Dray: Send + Sync + 'static {
    fn start(&self, want: &Want, prompt: &str) -> impl Future<Output = Result<Started, String>> + Send;
    fn bot_name(&self, bot: &str) -> impl Future<Output = Option<String>> + Send;
    /// Whether a session is still there to talk to.
    fn stands(&self, session: &str) -> impl Future<Output = bool> + Send;
    fn send(&self, session: &str, prompt: &str) -> impl Future<Output = Result<(), String>> + Send;
    /// A bot's chat, where it has one.
    fn chat(&self, bot: &str) -> impl Future<Output = Option<String>> + Send;
    /// Sends into a bot's chat, answering the session it went to.
    fn tell_bot(&self, bot: &str, prompt: &str) -> impl Future<Output = Result<String, String>> + Send;
    fn busy(&self, session: &str) -> impl Future<Output = bool> + Send;
    fn stop(&self, session: &str) -> impl Future<Output = Result<(), String>> + Send;
    fn permit(&self, session: &str, request: &str, option: &str) -> impl Future<Output = Result<(), String>> + Send;
    fn answer(&self, session: &str, request: &str, answers: HashMap<String, String>) -> impl Future<Output = Result<(), String>> + Send;
}

type Job = Pin<Box<dyn Future<Output = ()> + Send>>;

/// One queue per name, each run in order and none holding up another.
#[derive(Clone, Default)]
struct Lanes(Arc<Mutex<HashMap<String, VecDeque<Job>>>>);

impl Lanes {
    fn push(&self, name: &str, job: impl Future<Output = ()> + Send + 'static) {
        let mut lanes = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(waiting) = lanes.get_mut(name) {
            waiting.push_back(Box::pin(job));
            return;
        }
        lanes.insert(name.into(), VecDeque::new());
        let (all, name) = (self.clone(), name.to_string());
        let mut job: Job = Box::pin(job);
        tokio::spawn(async move {
            loop {
                // Its own task, so one job's panic is not the end of the lane.
                let _ = tokio::spawn(job).await;
                let mut lanes = all.0.lock().unwrap_or_else(|e| e.into_inner());
                match lanes.get_mut(&name).and_then(VecDeque::pop_front) {
                    Some(next) => job = next,
                    None => {
                        lanes.remove(&name);
                        return;
                    }
                }
            }
        });
    }
}

pub struct Engine<D> {
    api: Api,
    dray: D,
    live: Mutex<Live>,
    /// What people wrote, by thread, and what waits on a bot, by bot.
    inbound: Lanes,
    /// What Dray posts, by thread.
    outbound: Lanes,
    file: PathBuf,
}

impl<D: Dray> Engine<D> {
    pub fn new(api: Api, dray: D, file: PathBuf) -> Arc<Self> {
        let saved: Saved = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Arc::new(Self {
            api,
            dray,
            live: Mutex::new(Live::new(saved)),
            inbound: Default::default(),
            outbound: Default::default(),
            file,
        })
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes what is known and queues what that calls for, both under one
    /// lock, so a thread reads in the order things happened.
    fn act<T>(self: &Arc<Self>, change: impl FnOnce(&mut Live) -> (T, Vec<Out>)) -> T {
        let mut live = self.live();
        let (answer, out) = change(&mut live);
        for out in out {
            self.queue(out);
        }
        if std::mem::take(&mut live.unsaved) {
            self.save(&live.saved);
        }
        answer
    }

    fn save(&self, saved: &Saved) {
        let written = serde_json::to_vec(saved).map_err(std::io::Error::other).and_then(|b| crate::store::write_private_atomic(&self.file, &b));
        if let Err(e) = written {
            eprintln!("[slack] could not write {}: {e}", self.file.display());
        }
    }

    /// One of the server's own events.
    pub fn dray_event(self: &Arc<Self>, event: &str, payload: &Value) {
        self.act(|live| ((), live.take(event, payload)));
    }

    /// A message from Slack, taken once however often it is told.
    pub fn message(self: &Arc<Self>, message: Message) {
        if !self.live().first_sight(&message.place, &message.ts) {
            return;
        }
        let engine = self.clone();
        self.inbound.push(&message.key(), async move { engine.heard(message).await });
    }

    async fn heard(self: Arc<Self>, message: Message) {
        let key = message.key();
        if message.words.is_empty() && message.earlier.is_empty() && !message.partial {
            return self.whisper(&key, &message.user, "Say what you want done after the mention.").await;
        }
        if self.answered_in_words(&message).await {
            return;
        }
        let thread = self.live().saved.threads.get(&key).cloned();
        match thread {
            Some(Thread::Bot { id, .. }) => self.to_bots_thread(message, id).await,
            Some(Thread::Task(session)) if self.dray.stands(&session).await => {
                let done = match is_stop(&message.words) {
                    true => self.dray.stop(&session).await,
                    false => self.dray.send(&session, &message.asked().follow_up()).await,
                };
                if let Err(why) = done {
                    self.say(&key, format!("Couldn't pass that on: {why}"));
                }
            }
            // Nothing here yet, or its task was deleted since.
            _ => self.start(message).await,
        }
    }

    async fn whisper(&self, key: &Key, user: &str, words: &str) {
        let (place, thread) = live::split(key);
        if let Err(e) = self.api.whisper(place, thread, user, words).await {
            eprintln!("[slack] whisper: {e}");
        }
    }

    fn say(self: &Arc<Self>, key: &Key, words: impl Into<String>) {
        self.queue(Out::Say { key: key.clone(), text: words.into() });
    }

    async fn start(self: &Arc<Self>, message: Message) {
        let key = message.key();
        let want = match &message.to {
            To::Bot { bot } => return self.to_bot(key, bot.clone(), message.asked().to_bot()),
            To::Task(want) => want,
        };
        self.live().begin();
        let started = self.dray.start(want, &message.asked().brief()).await;
        self.act(|live| match started {
            Ok(Started { session, place }) => {
                live.bind(&key, Thread::Task(session.clone()));
                let mut out = vec![Out::Say { key, text: format!("Started in {place}.") }];
                out.extend(live.begun(Some(&session)));
                ((), out)
            }
            Err(why) => {
                live.begun(None);
                ((), vec![Out::Say { key, text: format!("Couldn't start: {why}") }])
            }
        })
    }

    async fn to_bots_thread(self: &Arc<Self>, message: Message, bot: String) {
        let key = message.key();
        if !is_stop(&message.words) {
            return self.to_bot(key, bot, message.asked().to_bot());
        }
        // Only a turn that is this thread's: the bot may be busy for somebody else.
        if let Some(chat) = self.dray.chat(&bot).await.filter(|c| self.live().turn_is(c, &key)) {
            if let Err(why) = self.dray.stop(&chat).await {
                self.say(&key, format!("Couldn't stop it: {why}"));
            }
        }
    }

    /// Sends into a bot's chat, once the bot is done with anybody else's.
    fn to_bot(self: &Arc<Self>, key: Key, bot: String, prompt: String) {
        let engine = self.clone();
        self.act(|live| {
            // Known at once, so a reply sent while this waits its turn is not lost.
            if !live.saved.threads.contains_key(&key) {
                live.bind(&key, Thread::Bot { id: bot.clone(), chat: None });
            }
            ((), vec![])
        });
        self.inbound.push(&format!("bot {bot}"), async move {
            let waiting = tokio::time::Instant::now();
            let chat = loop {
                let chat = engine.dray.chat(&bot).await;
                let Some(session) = &chat else { break chat };
                if !engine.dray.busy(session).await || engine.live().turn_is(session, &key) || waiting.elapsed() > BOT_WAIT {
                    break chat;
                }
                tokio::time::sleep(BOT_POLL).await;
            };
            engine.act(|live| {
                live.begin();
                live.sending(&prompt, &key);
                if chat.is_some() {
                    live.bind(&key, Thread::Bot { id: bot.clone(), chat });
                }
                ((), vec![])
            });
            let sent = engine.dray.tell_bot(&bot, &prompt).await;
            engine.act(|live| match sent {
                Ok(chat) => {
                    live.bind(&key, Thread::Bot { id: bot, chat: Some(chat.clone()) });
                    ((), live.begun(Some(&chat)))
                }
                Err(why) => {
                    live.not_sent(&prompt);
                    live.begun(None);
                    ((), vec![Out::Say { key: key.clone(), text: format!("Couldn't reach the bot: {why}") }])
                }
            });
        });
    }

    /// Words where a question is open answer it. False where none is.
    async fn answered_in_words(self: &Arc<Self>, message: &Message) -> bool {
        let key = message.key();
        let Some(card) = self.live().answerable(&key).cloned() else { return false };
        let Some(question) = card.question().filter(|_| !message.words.is_empty() && !is_stop(&message.words)) else { return false };
        match live::read_answer(question, &message.words) {
            Some(answer) => self.answer(card.id, answer, &message.user).await,
            None => self.whisper(&key, &message.user, "That question takes one of its options. Press one, or answer with its number.").await,
        }
        true
    }

    /// Takes one answer, and sends them all once the last question has one.
    async fn answer(self: &Arc<Self>, card: u64, answer: String, user: &str) {
        let done = self.act(|live| {
            let Some(card) = live.card(card).filter(|c| !c.closed) else { return (None, vec![]) };
            let Some(asked) = card.question().map(|q| q.question.clone()) else { return (None, vec![]) };
            let settled = format!("*{}*\n{}, <@{user}>", text::escape(&asked), text::escape(&answer));
            let (id, key) = (card.id, card.key.clone());
            let What::Questions { questions, answers } = &mut card.what else { return (None, vec![]) };
            answers.push((asked, answer));
            let all = (answers.len() == questions.len()).then(|| (card.session.clone(), card.request.clone(), answers.iter().cloned().collect()));
            let mut out = vec![Out::Settle { key: key.clone(), id, text: Some(settled) }];
            if all.is_none() {
                out.push(Out::Card { key, id });
            }
            (all, out)
        });
        let Some((session, request, answers)) = done else { return };
        if let Err(why) = self.dray.answer(&session, &request, answers).await {
            self.act(|live| {
                let out = live.close(card, None);
                let key = live.card(card).map(|c| c.key.clone());
                ((), out.into_iter().chain(key.map(|key| Out::Say { key, text: format!("That question had closed: {why}") })).collect())
            });
        }
    }

    pub fn press(self: &Arc<Self>, press: Press) {
        let key = live::key(&press.place, &press.thread);
        let card = self.live().cards.iter().find(|c| c.key == key && !c.closed && c.post.as_deref() == Some(&press.card)).map(|c| c.id);
        let engine = self.clone();
        self.inbound.push(&key.clone(), async move {
            match card {
                Some(card) => engine.pressed(card, press.step, press.at, press.user).await,
                // From before a restart, which no card outlives.
                None => engine.whisper(&key, &press.user, "That one has closed.").await,
            }
        });
    }

    async fn pressed(self: Arc<Self>, card: u64, step: usize, at: usize, user: String) {
        // Read again: another press may have answered it while this one waited,
        // and a second press on a question must not answer the one after it.
        let Some(card) = self.live().card(card).filter(|c| !c.closed && c.step() == step).cloned() else { return };
        let label = card.buttons().get(at).map(|l| l.to_string());
        match &card.what {
            What::Questions { .. } => {
                if let Some(label) = label {
                    self.answer(card.id, label, &user).await;
                }
            }
            What::Permission { ask, options } => {
                let Some((option, _)) = options.get(at) else { return };
                if let Some(card) = self.live().card(card.id) {
                    card.by = Some(user);
                }
                // Its buttons go when Dray says it was decided, wherever that was.
                if let Err(why) = self.dray.permit(&card.session, &card.request, option).await {
                    eprintln!("[slack] permission: {why}");
                    self.act(|live| ((), live.close(card.id, Some(format!("{ask}\nThis had closed."))).into_iter().collect()));
                }
            }
        }
    }

    fn queue(self: &Arc<Self>, out: Out) {
        let engine = self.clone();
        self.outbound.push(&out.key().clone(), async move { engine.perform(out).await });
    }

    async fn perform(&self, out: Out) {
        let (place, thread) = live::split(out.key());
        match &out {
            Out::Say { text, .. } => {
                for post in text::posts(text) {
                    if self.post(out.key(), json!({ "text": post })).await.is_none() {
                        return;
                    }
                }
            }
            Out::Card { id, .. } => {
                let Some(body) = self.live().card(*id).map(|c| {
                    json!({ "text": c.body(), "buttons": c.buttons(), "step": c.step(), "own": c.takes_words() })
                }) else {
                    return;
                };
                let post = self.post(out.key(), body).await;
                if let Some(card) = self.live().card(*id) {
                    card.post = post;
                }
            }
            Out::Settle { id, text, .. } => {
                let post = self.live().card(*id).and_then(|c| c.post.clone());
                if let (Some(post), Some(text)) = (post, text) {
                    if let Err(e) = self.api.edit(place, thread, &post, text).await {
                        eprintln!("[slack] closing a card: {e}");
                    }
                }
                self.live().cards.retain(|c| c.id != *id || !c.closed);
            }
        }
    }

    /// Posts, trying again while the site can't be reached, so a network that
    /// drops at the end of a turn doesn't cost the thread its answer. A bot's
    /// thread reads under its name.
    async fn post(&self, key: &Key, mut body: Value) -> Option<String> {
        let (place, thread) = live::split(key);
        let bot = match self.live().saved.threads.get(key) {
            Some(Thread::Bot { id, .. }) => Some(id.clone()),
            _ => None,
        };
        if let Some(bot) = bot {
            body["as"] = json!(self.dray.bot_name(&bot).await);
        }
        for attempt in 0..POST_TRIES {
            match self.api.say(place, thread, body.clone()).await {
                Ok(post) => return Some(post),
                Err(ApiError::Unreachable(why)) if attempt + 1 < POST_TRIES => {
                    eprintln!("[slack] posting: {why}, trying again");
                    tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
                }
                Err(e) => {
                    eprintln!("[slack] posting: {e}");
                    return None;
                }
            }
        }
        None
    }
}

fn is_stop(words: &str) -> bool {
    words.trim_end_matches(['.', '!']).eq_ignore_ascii_case("stop")
}
