//! The rows of a bot's chat, worked out from its log (`lib/botTranscript.ts`).
//! A bot is talked to like a person, so its chat draws the conversation and the
//! tasks it started, never the tool calls between.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use chrono::{DateTime, Datelike, Local};
use ui_base::Value;
pub use ui_base::dray_core::events::has_text;
use ui_base::dray_core::events::{AgentEventPayload as P, LearnedFile};
use ui_base::turns::relay::strip_sender;
use ui_base::turns::{Event, draws_failure, draws_secret_answer};

use crate::sends::{Sent, bots_reached, sent_messages, started_id, starts_task};

/// A bot that asked this one something with `dray bot send --ask`.
#[derive(Clone, Debug, PartialEq)]
pub struct AskingBot {
    pub bot_id: String,
    pub title: String,
}

/// One thing a bot's chat draws.
#[derive(Clone, Debug)]
pub enum Item {
    /// `reaction` is the bot's emoji on it, the newest where it reacted twice.
    User {
        event: Event,
        reaction: Option<String>,
    },
    /// `replied_to`: the bots whose `--ask` this reply answers, since Dray
    /// passes a turn's last words back to each (bots/talk.rs).
    Assistant {
        event: Event,
        replied_to: Vec<AskingBot>,
    },
    /// An error, or a turn that failed: drawn as the transcript draws them, since
    /// a bot turn that fails before answering otherwise ends with no word why.
    Notice(Event),
    /// A task's pull request, posted by `dray session merge-card`, or issues
    /// posted by `dray session issue-card`.
    Card(Event),
    Task {
        key: String,
        session: String,
        ts: String,
        title: Option<String>,
    },
    Report {
        event: Event,
        session: String,
    },
    Sent {
        key: String,
        target: String,
        text: String,
        ts: String,
    },
    /// A message from another bot, by `dray bot send` or a send to its chat.
    BotMessage {
        event: Event,
        bot_id: String,
        title: String,
    },
    /// A message this bot sent another, `bot` being the name or id it used.
    /// `bot_id` is the one the CLI printed, absent from a send made before it did.
    BotSent {
        key: String,
        bot: String,
        bot_id: Option<String>,
        text: String,
        ts: String,
    },
    /// One file a turn changed in the bot's instructions, skills or memory, with
    /// whether the reader has since undone it.
    Learned {
        key: String,
        session: String,
        commit: String,
        file: LearnedFile,
        undone: bool,
        ts: String,
    },
    /// A routine's run that did not get through, under the name it had then.
    Routine {
        key: String,
        routine: String,
        name: String,
        fate: Fate,
        ts: String,
    },
}

/// Why a routine's run did not get through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fate {
    Missed,
    /// Stopped at its limit, after this many minutes.
    Stopped(Option<u32>),
    Failed,
}

impl Fate {
    /// `None` for one a later server adds, which has no words here yet.
    fn read(outcome: &str, minutes: Option<u32>) -> Option<Fate> {
        match outcome {
            "missed" => Some(Fate::Missed),
            "timed_out" => Some(Fate::Stopped(minutes)),
            "failed" => Some(Fate::Failed),
            _ => None,
        }
    }

    /// What its line says before the routine's name, and after it.
    pub fn words(self) -> (Option<&'static str>, Option<String>) {
        match self {
            Fate::Missed => (Some("Missed"), None),
            Fate::Stopped(minutes) => (Some("Stopped"), minutes.map(|m| format!("after {m}m"))),
            Fate::Failed => (None, Some("failed".into())),
        }
    }
}

impl Item {
    /// What tells its row from every other in the chat.
    pub fn key(&self) -> &str {
        match self {
            Item::Task { key, .. }
            | Item::Sent { key, .. }
            | Item::BotSent { key, .. }
            | Item::Learned { key, .. }
            | Item::Routine { key, .. } => key,
            Item::User { event, .. }
            | Item::Assistant { event, .. }
            | Item::Notice(event)
            | Item::Card(event)
            | Item::Report { event, .. }
            | Item::BotMessage { event, .. } => &event.id,
        }
    }

    /// When it happened, for the chat's time labels — never its order, which is
    /// the log's.
    pub fn time(&self) -> &str {
        match self {
            Item::Task { ts, .. }
            | Item::Sent { ts, .. }
            | Item::BotSent { ts, .. }
            | Item::Learned { ts, .. }
            | Item::Routine { ts, .. } => ts,
            Item::User { event, .. }
            | Item::Assistant { event, .. }
            | Item::Notice(event)
            | Item::Card(event)
            | Item::Report { event, .. }
            | Item::BotMessage { event, .. } => &event.ts,
        }
    }

    /// The event it draws, for a row that is one.
    pub fn event(&self) -> Option<&Event> {
        match self {
            Item::User { event, .. }
            | Item::Assistant { event, .. }
            | Item::Notice(event)
            | Item::Card(event)
            | Item::Report { event, .. }
            | Item::BotMessage { event, .. } => Some(event),
            Item::Task { .. }
            | Item::Sent { .. }
            | Item::BotSent { .. }
            | Item::Learned { .. }
            | Item::Routine { .. } => None,
        }
    }
}

/// By hand, since an `AgentEvent` has no equality: a committed one never
/// changes, so its id stands for it, and for all a row copies out of it.
impl PartialEq for Item {
    fn eq(&self, other: &Item) -> bool {
        if std::mem::discriminant(self) != std::mem::discriminant(other)
            || self.key() != other.key()
            || self.time() != other.time()
        {
            return false;
        }
        match (self, other) {
            (Item::User { reaction: a, .. }, Item::User { reaction: b, .. }) => a == b,
            (Item::Assistant { replied_to: a, .. }, Item::Assistant { replied_to: b, .. }) => a == b,
            (
                Item::Task { session, title, .. },
                Item::Task {
                    session: other_session,
                    title: other_title,
                    ..
                },
            ) => session == other_session && title == other_title,
            (
                Item::Sent { target, text, .. },
                Item::Sent {
                    target: other_target,
                    text: other_text,
                    ..
                },
            ) => target == other_target && text == other_text,
            (
                Item::BotSent { bot, bot_id, text, .. },
                Item::BotSent {
                    bot: other_bot,
                    bot_id: other_id,
                    text: other_text,
                    ..
                },
            ) => bot == other_bot && bot_id == other_id && text == other_text,
            (
                Item::Learned {
                    session,
                    commit,
                    file,
                    undone,
                    ..
                },
                Item::Learned {
                    session: other_session,
                    commit: other_commit,
                    file: other_file,
                    undone: other_undone,
                    ..
                },
            ) => session == other_session && commit == other_commit && file == other_file && undone == other_undone,
            _ => true,
        }
    }
}

/// What a bot's chat draws: its items, with each run of one sort that nothing
/// else interrupts folded into one line.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    One(Item),
    /// Reports and sends alone, never empty.
    Talk {
        key: String,
        items: Vec<Item>,
    },
    /// Two or more things learned.
    Learned {
        key: String,
        items: Vec<Item>,
    },
    /// Two or more tasks started.
    Started {
        key: String,
        items: Vec<Item>,
    },
    /// The same thing happening to one routine, each time it did, never empty.
    Routine {
        key: String,
        items: Vec<Item>,
    },
}

impl Row {
    /// What tells it from every other row.
    pub fn key(&self) -> &str {
        match self {
            Row::One(item) => item.key(),
            Row::Talk { key, .. } | Row::Learned { key, .. } | Row::Started { key, .. } | Row::Routine { key, .. } => {
                key
            }
        }
    }

    /// What it draws, one or a run.
    pub fn items(&self) -> &[Item] {
        match self {
            Row::One(item) => std::slice::from_ref(item),
            Row::Talk { items, .. }
            | Row::Learned { items, .. }
            | Row::Started { items, .. }
            | Row::Routine { items, .. } => items,
        }
    }

    /// When it happened, or the first of it did.
    pub fn time(&self) -> &str {
        self.items().first().map_or("", Item::time)
    }
}

/// How Dray opens every review it sends (`learn::REVIEW`).
const REVIEW: &str = "Review:";
/// How `nudge_bot` opens every nudge it sends.
const NUDGE: &str = "Stall nudge:";

/// An `--ask` the open turn will answer: the server passes the turn's last reply
/// back unless the bot wrote to the asker itself, by bot or into its chat by
/// session id (`talk::answered`).
struct Ask {
    bot: AskingBot,
    /// Where it landed among the items.
    at: usize,
    chat: String,
}

/// What a shell command did in a bot's chat.
struct Command {
    starts: bool,
    sent: Vec<Sent>,
}

/// The shell commands already read, by event. A chat is worked out again on
/// each thing its log gains, and a long one holds hundreds of them.
#[derive(Default)]
pub struct Commands(HashMap<String, (Event, Rc<Command>)>);

impl Commands {
    fn read(&mut self, event: &Event, cmd: &str) -> Rc<Command> {
        if let Some((of, read)) = self.0.get(&event.id)
            && Arc::ptr_eq(of, event)
        {
            return read.clone();
        }
        let read = Rc::new(Command {
            starts: starts_task(cmd),
            sent: sent_messages(cmd),
        });
        self.0.insert(event.id.clone(), (event.clone(), read.clone()));
        read
    }

    /// Lets go of all but those among `events`.
    pub fn keep(&mut self, events: &[Event]) {
        let held: HashSet<&str> = events.iter().map(|e| e.id.as_str()).collect();
        self.0.retain(|id, _| held.contains(id.as_str()));
    }
}

/// The rows of a bot's chat, in log order.
///
/// A task is the `task_started` the server logs as it creates one. A log from
/// before that event has only the bot's `dray session new` call and the id it
/// prints alone on its first stdout line, read as a fallback for an id no
/// event names, so no task draws twice.
pub fn items(events: &[Event], commands: &mut Commands) -> Vec<Item> {
    let facts = Facts::read(events);
    let mut items: Vec<Item> = Vec::new();
    let mut ran: HashMap<&str, Rc<Command>> = HashMap::new();
    // Inside a turn Dray's review opened, whose words are for nobody: told to
    // write no reply, the bot sometimes explains itself anyway. It ends with
    // that turn, since a hand-back's turn logs no prompt to end it (#2239).
    let mut review = false;
    let mut asks: Vec<Ask> = Vec::new();
    for event in events.iter().filter(|e| e.subagent.is_none()) {
        let ts = || event.ts.clone();
        match &event.payload {
            P::UserMessage {
                text, from, kickoff, ..
            } => {
                review = *kickoff && text.starts_with(REVIEW);
                // A task's report-back is the bot's input, not the reader's: the bot's
                // reply carries what it said, so the chat names who wrote and folds the rest.
                match from {
                    Some(from) => match from.bot_id.clone().filter(|id| !id.is_empty()) {
                        Some(bot_id) => {
                            let title = from.title.clone();
                            if from.ask == Some(true) {
                                asks.push(Ask {
                                    bot: AskingBot {
                                        bot_id: bot_id.clone(),
                                        title: title.clone(),
                                    },
                                    at: items.len(),
                                    chat: from.session_id.to_lowercase(),
                                });
                            }
                            items.push(Item::BotMessage {
                                event: event.clone(),
                                bot_id,
                                title,
                            });
                        }
                        None => items.push(Item::Report {
                            event: event.clone(),
                            session: from.session_id.clone(),
                        }),
                    },
                    None if !kickoff => items.push(Item::User {
                        event: event.clone(),
                        reaction: facts.reactions.get(event.id.as_str()).map(|r| r.to_string()),
                    }),
                    None => {}
                }
            }
            P::AssistantText { text, .. } if has_text(text) && !review => items.push(Item::Assistant {
                event: event.clone(),
                replied_to: Vec::new(),
            }),
            P::Error { .. } | P::Notice { .. } => items.push(Item::Notice(event.clone())),
            P::MergeCard { .. } | P::IssueCard { .. } => items.push(Item::Card(event.clone())),
            P::SecretAnswered { outcome, .. } if draws_secret_answer(outcome) => {
                items.push(Item::Notice(event.clone()));
            }
            P::TaskStarted { task_id, title } => {
                let card = facts.card_titles.get(task_id.as_str());
                items.push(Item::Task {
                    key: event.id.clone(),
                    session: task_id.clone(),
                    ts: ts(),
                    title: Some(card.map_or_else(|| title.clone(), |t| t.to_string())),
                });
            }
            P::Learned { commit, files } => items.extend(files.iter().map(|file| Item::Learned {
                key: format!("{}:{}", event.id, file.path),
                session: event.session_id.clone(),
                commit: commit.clone(),
                file: file.clone(),
                undone: facts.undone.contains(&(commit.as_str(), file.path.as_str())),
                ts: ts(),
            })),
            P::RoutineOutcome {
                routine_id,
                name,
                outcome,
                minutes,
            } => items.extend(Fate::read(outcome, *minutes).map(|fate| Item::Routine {
                key: event.id.clone(),
                routine: routine_id.clone(),
                name: name.clone(),
                fate,
                ts: ts(),
            })),
            P::TurnCompleted { final_text, .. } => {
                let failed = draws_failure(event);
                if failed {
                    // The harness says the failure twice, as text and on the turn; the
                    // red row wins, as in the transcript.
                    if repeats(items.last(), final_text.as_deref()) {
                        items.pop();
                    }
                    items.push(Item::Notice(event.clone()));
                }
                review = false;
                let last = items.iter().rposition(|i| matches!(i, Item::Assistant { .. }));
                if let Some(last) = last.filter(|_| !failed)
                    && let Item::Assistant { replied_to, .. } = &mut items[last]
                {
                    let answered = asks.iter().filter(|a| a.at <= last).map(|a| a.bot.clone());
                    let answered: Vec<_> = answered.collect();
                    if !answered.is_empty() {
                        *replied_to = answered;
                    }
                }
                asks.clear();
            }
            P::ToolCallStarted { call_id, input, .. } => {
                if let Some(cmd) = command(input) {
                    ran.insert(call_id, commands.read(event, &cmd));
                }
            }
            // One command can both start a task and send, so each is read on its own.
            P::ToolCallCompleted { call_id, result } if !result.is_error => {
                let Some(cmd) = ran.get(call_id.as_str()) else {
                    continue;
                };
                if cmd.starts
                    && let Some(id) = started_id(&result.text)
                    && !facts.announced.contains(id)
                {
                    items.push(Item::Task {
                        key: call_id.clone(),
                        session: id.into(),
                        ts: ts(),
                        title: facts.card_titles.get(id).map(|t| t.to_string()),
                    });
                }
                // The id the CLI printed still names the bot after a rename.
                let mut reached = bots_reached(&result.text).into_iter();
                for (i, Sent { target, text, bot }) in cmd.sent.iter().enumerate() {
                    let key = format!("{call_id}:{i}");
                    let to = target.to_lowercase();
                    if *bot {
                        let bot_id = reached.next();
                        asks.retain(|Ask { bot, .. }| {
                            Some(&bot.bot_id) != bot_id.as_ref()
                                && bot.bot_id != *target
                                && bot.title.to_lowercase() != to
                        });
                        items.push(Item::BotSent {
                            key,
                            bot: target.clone(),
                            bot_id,
                            text: text.clone(),
                            ts: ts(),
                        });
                    } else {
                        asks.retain(|a| !a.chat.starts_with(&to));
                        items.push(Item::Sent {
                            key,
                            target: target.clone(),
                            text: text.clone(),
                            ts: ts(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    items
}

/// What the whole log says about a row, read before any is made: each of these
/// lands after the row it changes.
#[derive(Default)]
struct Facts<'a> {
    /// Merging from a card settles the task, which takes it off the active index
    /// a task's row is named from, so its start line is named from the card.
    card_titles: HashMap<&'a str, &'a str>,
    announced: HashSet<&'a str>,
    /// The bot's newest reaction on each message, by message id.
    reactions: HashMap<&'a str, &'a str>,
    /// Every lesson the reader undid, by commit and path.
    undone: HashSet<(&'a str, &'a str)>,
}

impl<'a> Facts<'a> {
    fn read(events: &'a [Event]) -> Facts<'a> {
        let mut facts = Facts::default();
        for event in events {
            match &event.payload {
                P::MergeCard { task_id, title, .. } => {
                    facts.card_titles.insert(task_id, title);
                }
                P::TaskStarted { task_id, .. } => {
                    facts.announced.insert(task_id);
                }
                P::Reaction {
                    message_id,
                    emoji,
                    by_user: false,
                } => {
                    facts.reactions.insert(message_id, emoji);
                }
                P::LearnedUndone { commit, path } => {
                    facts.undone.insert((commit.as_str(), path.as_str()));
                }
                _ => {}
            }
        }
        facts
    }
}

/// Whether `last` is the bot saying the very sentence its turn failed with.
fn repeats(last: Option<&Item>, sentence: Option<&str>) -> bool {
    let sentence = sentence.unwrap_or_default().trim();
    let Some(Item::Assistant { event, .. }) = last else {
        return false;
    };
    let P::AssistantText { text, .. } = &event.payload else {
        return false;
    };
    !sentence.is_empty() && text.trim() == sentence
}

fn command(input: &Value) -> Option<String> {
    match input.get("command")? {
        Value::String(cmd) => Some(cmd.clone()),
        Value::Array(words) => Some(words.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
        _ => None,
    }
}

/// Folds each uninterrupted run of messages between the bot and its tasks, of
/// things it learned or of tasks it started into one row, the way a chat
/// collapses a burst of messages to several people. Sorts never mix, and one
/// lesson or one task stays a row of its own. A routine's run folds only onto
/// the same thing happening to the same routine.
///
/// `held` are the keys rows were drawn under before. A run keeps the one it had
/// when an older page adds to its start, and with it the reader's place and
/// whether they had it open.
pub fn rows(items: Vec<Item>, held: &HashSet<String>) -> Vec<Row> {
    let sort = |item: &Item| match item {
        Item::Report { .. } | Item::Sent { .. } => Some(0),
        Item::Learned { .. } => Some(1),
        Item::Task { .. } => Some(2),
        _ => None,
    };
    let joins = |run: &Item, item: &Item| match (run, item) {
        (
            Item::Routine { routine, fate, .. },
            Item::Routine {
                routine: other,
                fate: how,
                ..
            },
        ) => routine == other && fate == how,
        _ => sort(item).is_some() && sort(run) == sort(item),
    };
    let mut runs: Vec<Vec<Item>> = Vec::new();
    for item in items {
        match runs.last_mut() {
            Some(run) if joins(&run[0], &item) => run.push(item),
            _ => runs.push(vec![item]),
        }
    }
    let row = |mut items: Vec<Item>| {
        let was = items.iter().map(Item::key).find(|key| held.contains(*key));
        let key = was.unwrap_or(items[0].key()).to_string();
        match (&items[0], items.len()) {
            (Item::Report { .. } | Item::Sent { .. }, _) => Row::Talk { key, items },
            (Item::Learned { .. }, 2..) => Row::Learned { key, items },
            (Item::Task { .. }, 2..) => Row::Started { key, items },
            (Item::Routine { .. }, _) => Row::Routine { key, items },
            _ => Row::One(items.remove(0)),
        }
    };
    runs.into_iter().map(row).collect()
}

/// The pause after which a chat says the time again, as a messenger does.
const TIME_GAP_MS: i64 = 15 * 60_000;

/// Whether a row opens with a time label: the first one does, and any after a
/// pause of `TIME_GAP_MS` or more since the one before.
pub fn starts_time_run(prev: Option<&str>, at: &str) -> bool {
    let Some(prev) = prev else { return true };
    let read = |stamp| DateTime::parse_from_rfc3339(stamp).map(|t| t.timestamp_millis());
    matches!((read(prev), read(at)), (Ok(prev), Ok(at)) if at - prev >= TIME_GAP_MS)
}

/// A messenger's time label, vaguer with age: "Today 18:44", "Yesterday 18:44",
/// "Tuesday 18:44" within the week, "Tue, Nov 10 18:21" before it, with the
/// year once it is not this one. A 24-hour clock, as the sidebar keeps.
pub fn chat_time(iso: &str, now_ms: i64) -> String {
    let (Ok(at), Some(now)) = (
        DateTime::parse_from_rfc3339(iso),
        DateTime::from_timestamp_millis(now_ms),
    ) else {
        return String::new();
    };
    let (at, now) = (at.with_timezone(&Local), now.with_timezone(&Local));
    let days = (now.date_naive() - at.date_naive()).num_days();
    let format = match days {
        0 => "Today %H:%M",
        1 => "Yesterday %H:%M",
        2..7 => "%A %H:%M",
        _ if at.year() == now.year() => "%a, %b %-d %H:%M",
        _ => "%a, %b %-d, %Y %H:%M",
    };
    at.format(format).to_string()
}

/// Where unread replies begin: the first of the bot's replies after the
/// reader's own last message, the point they had read up to.
pub fn first_unread(items: &[Item]) -> Option<&str> {
    let read = items.iter().rposition(|i| matches!(i, Item::User { .. }));
    let after = &items[read.map_or(0, |at| at + 1)..];
    after
        .iter()
        .find(|i| matches!(i, Item::Assistant { .. }))
        .map(Item::key)
}

/// Where unread replies begin among the items the chat held when it opened,
/// `up_to` being the last of them. `None` while not yet known: the reader's
/// last message may sit above what is loaded, so it is settled once one of
/// theirs is loaded or the whole chat is (`complete`).
pub fn unread_start(items: &[Item], up_to: Option<&str>, complete: bool) -> Option<Option<String>> {
    let Some(up_to) = up_to else { return Some(None) };
    let end = items.iter().position(|i| i.key() == up_to);
    let seen = end.map_or(items, |end| &items[..=end]);
    if !complete && !seen.iter().any(|i| matches!(i, Item::User { .. })) {
        return None;
    }
    Some(first_unread(seen).map(String::from))
}

/// What sort of file was learned. One a later server adds reads as a plain
/// Lesson rather than nothing.
fn file_kind(file: &LearnedFile) -> &'static str {
    match file.kind.as_str() {
        "instructions" => "Rule",
        "skill" => "Skill",
        "memory" => "Memory",
        _ => "Lesson",
    }
}

/// The grey word a run of Learned lines opens with: the kind they all are,
/// whether new, changed or removed, else Learned.
pub fn run_kind(items: &[Item]) -> &'static str {
    let mut kinds = items.iter().filter_map(|item| match item {
        Item::Learned { file, .. } => Some(file_kind(file)),
        _ => None,
    });
    let first = kinds.next().unwrap_or("Learned");
    if kinds.all(|kind| kind == first) {
        first
    } else {
        "Learned"
    }
}

/// The grey word a Learned line opens with: Rule, New skill, Removed memory.
pub fn lesson_kind(file: &LearnedFile) -> String {
    let kind = file_kind(file);
    match file.change.as_str() {
        "added" => format!("New {}", kind.to_lowercase()),
        "removed" => format!("Removed {}", kind.to_lowercase()),
        _ => kind.into(),
    }
}

/// What a stalled task's row in the "Waiting on you" card scrolls the chat to,
/// by item key: the bot's reply to the task's last report, everything it did
/// before the next message came in. The report itself stays folded, since the
/// reply already says what it held. A stall nudge is Dray's, not the task's, so
/// it is skipped. Empty where there is no reply to point at, and the card opens
/// the task instead.
pub fn task_context(items: &[Item], session: &str) -> HashSet<String> {
    let reported = |item: &Item| match item {
        Item::Report {
            event, session: from, ..
        } if from == session => match &event.payload {
            P::UserMessage { text, from, .. } => !strip_sender(text, from.as_ref()).starts_with(NUDGE),
            _ => false,
        },
        _ => false,
    };
    let Some(at) = items.iter().rposition(reported) else {
        return HashSet::new();
    };
    let came_in = |i: &&Item| matches!(i, Item::User { .. } | Item::Report { .. } | Item::BotMessage { .. });
    let reply = items[at + 1..].iter().take_while(|i| !came_in(i));
    reply.map(|i| i.key().to_string()).collect()
}

/// Whether the turn now open was started by Dray's review, whose reply is
/// hidden, so nothing it streams may draw a bubble either. A turn closed since
/// the newest prompt means this one opened with none, like a hand-back's.
pub fn in_review_turn(events: &[Event]) -> bool {
    let opened = events.iter().rev().filter(|e| e.subagent.is_none());
    let mut opened = opened.filter_map(|event| match &event.payload {
        P::TurnCompleted { .. } => Some(false),
        P::UserMessage { text, kickoff, .. } => Some(*kickoff && text.starts_with(REVIEW)),
        _ => None,
    });
    opened.next().unwrap_or(false)
}

/// The sessions a bot chat draws, oldest first: the newest, and each one before
/// it only once the one after it is read back to its start, which `older_before`
/// says it is not. The chat opens on its tail and reads further back as the
/// reader scrolls, so drawing an earlier session sooner would open a gap the
/// reader could not see.
pub fn drawn_segments<T>(segments: &[T], older_before: impl Fn(&T) -> bool) -> &[T] {
    let from = segments.iter().rposition(older_before).unwrap_or(0);
    &segments[from..]
}

#[cfg(test)]
#[path = "items_tests.rs"]
mod tests;
