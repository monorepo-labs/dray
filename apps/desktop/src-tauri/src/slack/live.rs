//! What each Slack thread is about, and what Dray's own events mean for it.
//! No network here: an event goes in, and what to post comes out.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::text::{clip, escape};

/// Threads remembered; the oldest go first.
const THREADS: usize = 2000;
const SEEN: usize = 1000;
/// Events held for a session still being started.
const EARLY: usize = 500;

/// `place:thread`: the site's own name for a workspace's channel, and Slack's
/// id of the thread's opening message.
pub type Key = String;

pub fn key(place: &str, thread: &str) -> Key {
    format!("{place}:{thread}")
}

pub fn split(key: &str) -> (&str, &str) {
    key.split_once(':').unwrap_or((key, ""))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thread {
    /// The task this thread started.
    Task(String),
    /// A bot, and the session its chat last ran in.
    Bot { id: String, chat: Option<String> },
}

/// `<home>/slack-threads.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub threads: BTreeMap<Key, Thread>,
    /// Tasks a bot started for a thread, whose cards belong in it.
    pub tasks: BTreeMap<String, Key>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub question: String,
    #[serde(default)]
    pub multi_select: bool,
    #[serde(default)]
    pub options: Vec<Choice>,
    #[serde(default)]
    pub free_text: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Choice {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Permission { ask: String, options: Vec<(String, String)> },
    Questions { questions: Vec<Question>, answers: Vec<(String, String)> },
}

/// A message with buttons, open until somebody answers it.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub id: u64,
    pub key: Key,
    pub session: String,
    pub request: String,
    /// The task's title, where the thread is a bot's and may hold several.
    pub from: Option<String>,
    pub what: What,
    /// Its message as the site names it, once posted.
    pub post: Option<String>,
    /// Who pressed its button in Slack.
    pub by: Option<String>,
    pub closed: bool,
}

/// Something to do in a thread, in order with everything else there.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    Say { key: Key, text: String },
    /// Posts a card, or a question card's next question.
    Card { key: Key, id: u64 },
    /// Rewrites a card's message without its buttons, and forgets the card once closed.
    Settle { key: Key, id: u64, text: Option<String> },
}

impl Out {
    pub fn key(&self) -> &Key {
        match self {
            Out::Say { key, .. } | Out::Card { key, .. } | Out::Settle { key, .. } => key,
        }
    }
}

/// A bot chat's running turn: which threads its messages came from.
#[derive(Debug, Default)]
struct Turn {
    said: Option<String>,
    threads: BTreeSet<Key>,
    /// Something else joined it: the app, a routine, another bot.
    others: bool,
}

impl Turn {
    fn only(&self) -> Option<&Key> {
        self.threads.first().filter(|_| self.threads.len() == 1 && !self.others)
    }
}

/// What a session is to Slack.
enum Role {
    Task(Key),
    /// A task a bot started for this thread.
    BotTask(Key),
    BotChat,
}

#[derive(Default)]
pub struct Live {
    pub saved: Saved,
    /// `saved` differs from what is on disk.
    pub unsaved: bool,
    pub cards: Vec<Card>,
    seen: VecDeque<String>,
    turns: HashMap<String, Turn>,
    /// Prompts sent to a bot, until its chat logs them: which thread each is from.
    sent: Vec<(String, Key)>,
    /// Bot tasks' titles, for their cards.
    titles: HashMap<String, String>,
    starting: usize,
    early: Vec<(String, String, Value)>,
    next: u64,
}

fn text_of(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

impl Live {
    pub fn new(saved: Saved) -> Self {
        Self { saved, ..Default::default() }
    }

    /// True the first time a message is met. Slack tells the site again what it
    /// thinks was missed, and Start can be pressed twice.
    pub fn first_sight(&mut self, place: &str, ts: &str) -> bool {
        let id = key(place, ts);
        if self.seen.contains(&id) {
            return false;
        }
        self.seen.push_back(id);
        if self.seen.len() > SEEN {
            self.seen.pop_front();
        }
        true
    }

    pub fn bind(&mut self, key: &Key, thread: Thread) {
        self.unsaved = true;
        self.saved.threads.insert(key.clone(), thread);
        while self.saved.threads.len() > THREADS {
            let oldest = self.saved.threads.keys().min_by(|a, b| split(a).1.cmp(split(b).1)).cloned();
            let Some(oldest) = oldest else { return };
            self.saved.threads.remove(&oldest);
            self.saved.tasks.retain(|_, k| *k != oldest);
        }
    }

    /// Holds the events of sessions not known yet, since a new one's first
    /// events come before its id does.
    pub fn begin(&mut self) {
        self.starting += 1;
    }

    /// The start is over, and `session` known where it worked: what its events
    /// so far mean.
    pub fn begun(&mut self, session: Option<&str>) -> Vec<Out> {
        self.starting = self.starting.saturating_sub(1);
        let held = std::mem::take(&mut self.early);
        let (mine, rest): (Vec<_>, Vec<_>) = held.into_iter().partition(|(s, _, _)| Some(s.as_str()) == session);
        if self.starting > 0 {
            self.early = rest;
        }
        mine.into_iter().flat_map(|(_, event, payload)| self.take(&event, &payload)).collect()
    }

    /// Marks `prompt`, about to go to a bot, as from `key`.
    pub fn sending(&mut self, prompt: &str, key: &Key) {
        self.sent.push((prompt.trim().to_string(), key.clone()));
    }

    pub fn not_sent(&mut self, prompt: &str) {
        if let Some(at) = self.sent.iter().position(|(p, _)| p == prompt.trim()) {
            self.sent.remove(at);
        }
    }

    /// Whether the turn running in a bot's chat is `key`'s alone, so another
    /// message from there may join it.
    pub fn turn_is(&self, chat: &str, key: &Key) -> bool {
        self.turns.get(chat).and_then(Turn::only) == Some(key)
    }

    pub fn open_card(&mut self, key: &Key, session: &str, request: &str, from: Option<String>, what: What) -> Out {
        self.next += 1;
        let id = self.next;
        self.cards.push(Card {
            id, key: key.clone(), session: session.into(), request: request.into(), from, what, post: None, by: None, closed: false,
        });
        Out::Card { key: key.clone(), id }
    }

    pub fn card(&mut self, id: u64) -> Option<&mut Card> {
        self.cards.iter_mut().find(|c| c.id == id)
    }

    /// The open question a reply in `key` answers in words.
    pub fn answerable(&self, key: &Key) -> Option<&Card> {
        self.cards.iter().rev().find(|c| c.key == *key && !c.closed && !matches!(c.what, What::Permission { .. }))
    }

    pub fn close(&mut self, id: u64, text: Option<String>) -> Option<Out> {
        let card = self.card(id).filter(|c| !c.closed)?;
        card.closed = true;
        Some(Out::Settle { key: card.key.clone(), id, text })
    }

    fn role(&self, session: &str) -> Option<Role> {
        if let Some(key) = self.saved.tasks.get(session) {
            return Some(Role::BotTask(key.clone()));
        }
        self.saved.threads.iter().find_map(|(key, thread)| match thread {
            Thread::Task(id) if id == session => Some(Role::Task(key.clone())),
            Thread::Bot { chat: Some(chat), .. } if chat == session => Some(Role::BotChat),
            _ => None,
        })
    }

    /// What one of Dray's events means for Slack.
    pub fn take(&mut self, event: &str, payload: &Value) -> Vec<Out> {
        let whose = if event == "session_created" { "parentSessionId" } else { "sessionId" };
        let Some(session) = payload[whose].as_str() else { return vec![] };
        let Some(role) = self.role(session) else {
            if self.starting > 0 && self.early.len() < EARLY {
                self.early.push((session.into(), event.into(), payload.clone()));
            }
            return vec![];
        };
        if event == "session_created" {
            return self.task_started(session, &role, payload);
        }
        let p = &payload["payload"];
        let main = payload["subagent"].is_null();
        // The thread a card or a line of this session's goes to.
        let home = match &role {
            Role::Task(key) | Role::BotTask(key) => Some(key.clone()),
            Role::BotChat => self.turns.get(session).and_then(|t| t.only().cloned()),
        };
        match p["type"].as_str().unwrap_or_default() {
            "user_message" if matches!(role, Role::BotChat) => {
                self.note_origin(session, p);
                vec![]
            }
            "assistant_text" if main => {
                if let Some(said) = text_of(&p["text"]) {
                    self.turns.entry(session.into()).or_default().said = Some(said);
                }
                vec![]
            }
            "turn_completed" if main => self.turn_over(session, &role, p),
            kind @ ("permission_requested" | "questions_asked") => {
                let Some(home) = home else { return vec![] };
                let from = matches!(role, Role::BotTask(_))
                    .then(|| self.titles.get(session).cloned().unwrap_or_else(|| "a task".into()));
                let what = if kind == "permission_requested" {
                    permission(p)
                } else {
                    let questions = serde_json::from_value(p["questions"].clone()).unwrap_or_default();
                    What::Questions { questions, answers: vec![] }
                };
                let request = p["requestId"].as_str().unwrap_or_default();
                vec![self.open_card(&home, session, request, from, what)]
            }
            "permission_decided" => {
                let request = p["requestId"].as_str().unwrap_or_default();
                let Some(card) = self.cards.iter().find(|c| c.session == session && c.request == request && !c.closed) else {
                    return vec![];
                };
                // Taken back by the agent or a stop: nobody answered it.
                let withdrawn = p["automatic"] == true;
                let text = match &card.what {
                    // Each question's message already says its answer.
                    What::Questions { questions, answers } if answers.len() >= questions.len() => None,
                    What::Questions { .. } if withdrawn => Some("No longer needed.".to_string()),
                    What::Questions { .. } => Some("Answered in Dray.".to_string()),
                    What::Permission { ask, .. } if withdrawn => Some(format!("{ask}\n*No longer needed*")),
                    What::Permission { ask, .. } => {
                        let label = escape(p["label"].as_str().unwrap_or("Answered"));
                        let by = card.by.as_ref().map_or("in Dray".to_string(), |u| format!("<@{u}>"));
                        Some(format!("{ask}\n*{label}*, {by}"))
                    }
                };
                let id = card.id;
                self.close(id, text).into_iter().collect()
            }
            "secret_requested" => match home {
                Some(key) if !matches!(role, Role::BotChat) => {
                    let name = p["label"].as_str().or(p["name"].as_str()).unwrap_or("a secret");
                    vec![Out::Say { key, text: format!("Needs {name}. Give it in the Dray app, never here.") }]
                }
                _ => vec![],
            },
            _ => vec![],
        }
    }

    fn task_started(&mut self, parent: &str, role: &Role, item: &Value) -> Vec<Out> {
        let Some(id) = item["sessionId"].as_str() else { return vec![] };
        let (key, by_bot) = match role {
            Role::Task(key) | Role::BotTask(key) => (key.clone(), false),
            Role::BotChat => match self.turns.get(parent).and_then(|t| t.only().cloned()) {
                Some(key) => (key, true),
                None => return vec![],
            },
        };
        self.unsaved = true;
        self.saved.tasks.insert(id.into(), key.clone());
        let title = clip(item["title"].as_str().unwrap_or_default().lines().next().unwrap_or_default(), 100);
        if !title.is_empty() {
            self.titles.insert(id.into(), title.clone());
        }
        match by_bot {
            true if title.is_empty() => vec![Out::Say { key, text: "Started a task.".into() }],
            true => vec![Out::Say { key, text: format!("Started a task: {title}") }],
            false => vec![],
        }
    }

    /// Which thread a message into a bot's chat belongs to.
    fn note_origin(&mut self, chat: &str, p: &Value) {
        // Dray's own hidden prompts are nobody's words.
        if p["kickoff"] == true {
            return;
        }
        let text = p["text"].as_str().unwrap_or_default().trim_start();
        let from = match p["from"]["sessionId"].as_str() {
            Some(sender) => self.saved.tasks.get(sender).cloned(),
            None => self.sent.iter().position(|(sent, _)| text.starts_with(sent)).map(|at| self.sent.remove(at).1),
        };
        let turn = self.turns.entry(chat.into()).or_default();
        match from {
            Some(key) => drop(turn.threads.insert(key)),
            None => turn.others = true,
        }
    }

    fn turn_over(&mut self, session: &str, role: &Role, p: &Value) -> Vec<Out> {
        let turn = self.turns.remove(session).unwrap_or_default();
        // A stopped turn takes its questions with it, and a reply meant for
        // the next one must not answer them.
        let stale: Vec<u64> = self
            .cards
            .iter()
            .filter(|c| c.session == session && matches!(c.what, What::Questions { .. }))
            .map(|c| c.id)
            .collect();
        let mut out: Vec<Out> = stale.into_iter().filter_map(|id| self.close(id, Some("Closed without an answer.".into()))).collect();

        let reason = p["stopReason"].as_str().unwrap_or_default();
        let said = text_of(&p["finalText"]).or(turn.said.clone());
        let text = if reason.starts_with("aborted") || matches!(reason, "interrupted" | "cancelled") {
            Some("Stopped.".to_string())
        } else if p["status"] == "error" {
            Some(format!("That turn failed: {}", said.as_deref().unwrap_or("no reason given")))
        } else {
            said
        };
        match role {
            Role::Task(key) => {
                let text = text.unwrap_or_else(|| "Done.".into());
                out.push(Out::Say { key: key.clone(), text });
            }
            // It reports to its bot, which says what is worth saying.
            Role::BotTask(_) => {}
            Role::BotChat => match (turn.only(), text) {
                (Some(key), Some(text)) => out.push(Out::Say { key: key.clone(), text }),
                (None, Some(_)) => {
                    let text = "Answered in the Dray app: that reply also covered something from outside this thread.";
                    out.extend(turn.threads.iter().map(|key| Out::Say { key: key.clone(), text: text.into() }));
                }
                (_, None) => {}
            },
        }
        out
    }
}

fn permission(p: &Value) -> What {
    let tool = p["displayName"].as_str().or(p["toolName"].as_str()).unwrap_or("a tool");
    let title = p["title"].as_str().or(p["description"].as_str()).unwrap_or_default();
    let input = &p["input"];
    let detail = ["command", "file_path", "path", "url", "pattern", "query"]
        .into_iter()
        .find_map(|k| input[k].as_str().map(str::to_string))
        .or_else(|| input.as_object().filter(|o| !o.is_empty()).map(|_| input.to_string()));
    let mut ask = format!("Wants to use *{}*", escape(tool));
    if !title.is_empty() {
        ask += &format!(": {}", escape(&clip(title, 300)));
    }
    if let Some(detail) = detail {
        // A backtick run would close the block early and hide what follows it.
        ask += &format!("\n```{}```", escape(&clip(&detail, 1500).replace("```", "'''")));
    }
    let options = p["options"].as_array().into_iter().flatten();
    let options = options.filter_map(|o| Some((o["id"].as_str()?.to_string(), o["label"].as_str()?.to_string()))).collect();
    What::Permission { ask, options }
}

impl Card {
    /// What each button says, by its place.
    pub fn buttons(&self) -> Vec<&str> {
        match &self.what {
            What::Permission { options, .. } => options.iter().map(|(_, label)| label.as_str()).collect(),
            What::Questions { .. } => match self.question() {
                Some(q) if !q.multi_select => q.options.iter().map(|o| o.label.as_str()).collect(),
                _ => vec![],
            },
        }
    }

    /// The question it is on now.
    pub fn question(&self) -> Option<&Question> {
        match &self.what {
            What::Questions { questions, answers } => questions.get(answers.len()),
            What::Permission { .. } => None,
        }
    }

    /// Whether it takes a reply in words, which buttons alone can't give.
    pub fn takes_words(&self) -> bool {
        self.question().is_some_and(|q| q.free_text || q.multi_select)
    }

    /// How many of its questions are answered.
    pub fn step(&self) -> usize {
        match &self.what {
            What::Questions { answers, .. } => answers.len(),
            _ => 0,
        }
    }

    pub fn body(&self) -> String {
        let said = match &self.what {
            What::Permission { ask, .. } => ask.clone(),
            What::Questions { .. } => self.question().map(ask_text).unwrap_or_default(),
        };
        match &self.from {
            Some(from) => format!("From {}: {said}", escape(from)),
            None => said,
        }
    }
}

fn ask_text(q: &Question) -> String {
    let mut out = format!("*{}*", escape(&q.question));
    for (at, option) in q.options.iter().enumerate() {
        out += &format!("\n{}. {}", at + 1, escape(&option.label));
        if let Some(why) = option.description.as_deref().filter(|d| !d.is_empty()) {
            out += &format!(": {}", escape(&clip(why, 200)));
        }
    }
    out + match (q.multi_select, q.free_text) {
        (true, _) => "\nPress Reply and name the ones you want, separated by commas.",
        (false, true) if q.options.is_empty() => "\nPress Reply to answer.",
        (false, true) => "\nPress one, or Reply in your own words.",
        (false, false) => "\nPress one.",
    }
}

/// A reply as an answer to `q`: a number or a label reads as that option, and
/// anything else as the person's own words, where the asker takes those.
pub fn read_answer(q: &Question, reply: &str) -> Option<String> {
    let option = |word: &str| {
        let word = word.trim().trim_end_matches('.');
        let by_number = word.parse::<usize>().ok().and_then(|n| q.options.get(n.checked_sub(1)?));
        by_number.or_else(|| q.options.iter().find(|o| o.label.eq_ignore_ascii_case(word))).map(|o| o.label.clone())
    };
    let picked = match q.multi_select {
        true => reply.split(',').map(option).collect::<Option<Vec<_>>>().map(|p| p.join(", ")),
        false => option(reply),
    };
    picked.or_else(|| q.free_text.then(|| reply.trim().to_string()))
}
