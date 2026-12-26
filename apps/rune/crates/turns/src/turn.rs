//! Turns: a prompt, the work under it, and the answer that closes it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use dray_core::events::{AgentEventPayload as P, SecretOutcome, ToolType, TurnStatus};

use crate::{Event, Transcript, tools};

/// How many calls in a row to one tool fold into a group. Any repeat does.
/// Never above the rows a finished turn folds at, or opening one shows loose
/// repeats under its summary.
pub const GROUP_MIN: usize = 2;

/// Consecutive calls to one tool, drawn as one row.
#[derive(Clone, Debug)]
pub struct ToolGroup {
    pub name: String,
    pub calls: Vec<Event>,
    /// Distinct targets, which is what the label counts: three edits to one file
    /// is "Edited 1 file".
    pub targets: usize,
    /// The one target, where the whole run hit one.
    pub target: Option<String>,
    pub key: String,
}

#[derive(Clone, Debug)]
pub enum Item {
    Event(Event),
    Group(ToolGroup),
}

impl Item {
    /// The row's key, the same from one build to the next.
    pub fn key(&self) -> &str {
        match self {
            Item::Event(e) => &e.id,
            Item::Group(g) => &g.key,
        }
    }

    /// Its events: a group's calls, or the one.
    pub fn events(&self) -> &[Event] {
        match self {
            Item::Event(e) => std::slice::from_ref(e),
            Item::Group(g) => &g.calls,
        }
    }

    /// Whether this draws a row.
    pub fn draws(&self) -> bool {
        match self {
            Item::Event(e) => draws_row(e),
            Item::Group(_) => true,
        }
    }

    /// A prompt typed into the running turn: the reader's own words, so a fold
    /// never hides it.
    pub fn is_prompt(&self) -> bool {
        matches!(self, Item::Event(e) if matches!(e.payload, P::UserMessage { .. }))
    }
}

/// A prompt and everything up to the event that closed it.
#[derive(Clone, Debug)]
pub struct Turn {
    /// Absent only where a transcript starts mid-conversation.
    pub prompt: Option<Event>,
    pub work: Vec<Item>,
    /// Merge, issue and secret rows, kept apart so no fold hides one.
    pub cards: Vec<Event>,
    /// The closing `turn_completed`, absent while the turn runs.
    pub completed: Option<Event>,
    /// What a folded turn ends on: the last message, which `work` holds too.
    pub final_text: Option<String>,
    pub tool_calls: usize,
    /// Messages a fold would hide, so not the one `final_text` repeats.
    pub messages: usize,
    /// Rows a fold would hide.
    pub rows: usize,
    pub key: String,
}

/// A stretch of a turn between queued prompts, folded behind a line of its own
/// so each prompt keeps its place.
#[derive(Clone, Debug)]
pub struct Segment<'a> {
    pub items: &'a [Item],
    /// A call here still runs, so the stretch stays open though a prompt closed it.
    pub running: bool,
    /// The prompt that ends the stretch, `None` on the last.
    pub prompt: Option<&'a Event>,
    pub tool_calls: usize,
    pub messages: usize,
    /// Zero draws no summary line.
    pub rows: usize,
}

impl Turn {
    /// The turn's work, cut at each queued prompt.
    pub fn segments(&self, transcript: &Transcript) -> Vec<Segment<'_>> {
        let pending = |item: &Item| {
            item.events().iter().any(
                |e| matches!(&e.payload, P::ToolCallStarted { call_id, .. } if transcript.result(call_id).is_none()),
            )
        };
        let cut = |items: &'_ [Item], prompt: Option<&'_ Event>| {
            let (mut tool_calls, mut messages) = (0, 0);
            for item in items {
                match item {
                    Item::Group(g) => tool_calls += g.calls.len(),
                    Item::Event(e) => match e.payload {
                        P::ToolCallStarted { .. } => tool_calls += 1,
                        P::AssistantText { .. } => messages += 1,
                        _ => {}
                    },
                }
            }
            let rows = items.iter().filter(|i| i.draws()).count();
            (
                self.completed.is_none() && prompt.is_some() && items.iter().any(pending),
                tool_calls,
                messages,
                rows,
            )
        };
        let mut segments = Vec::new();
        let mut from = 0;
        let ends = self.work.iter().enumerate().filter(|(_, i)| i.is_prompt());
        for (at, item) in ends.map(|(at, i)| (at, Some(i))).chain([(self.work.len(), None)]) {
            let items = &self.work[from..at];
            let prompt = item.and_then(|i| i.events().first());
            let (running, tool_calls, messages, rows) = cut(items, prompt);
            segments.push(Segment {
                items,
                running,
                prompt,
                tool_calls,
                messages,
                rows,
            });
            from = at + 1;
        }
        // The message `final_text` repeats is always in the last stretch.
        let raw: usize = segments.iter().map(|s| s.messages).sum();
        let discount = raw.saturating_sub(self.messages);
        if let Some(last) = segments.last_mut() {
            last.messages = last.messages.saturating_sub(discount);
            last.rows = last.rows.saturating_sub(discount);
        }
        segments
    }
}

/// A card a newer one replaced closes silently: the newer card is the row.
pub fn draws_secret_answer(outcome: &SecretOutcome) -> bool {
    use SecretOutcome::*;
    matches!(outcome, Saved | Declined | Used | SignedIn)
}

/// Whether an event draws a row in a turn's work. This decides what a fold
/// counts and what splits a run of calls, so it must match what is drawn.
pub fn draws_row(event: &Event) -> bool {
    match &event.payload {
        P::Reasoning { encrypted, text, .. } => !encrypted && !text.trim().is_empty(),
        P::SecretAnswered { outcome, .. } => draws_secret_answer(outcome),
        P::SecretRequested { bot, .. } => *bot,
        P::ContextCompacted { aborted, .. } => !aborted,
        // With a call, the call's own row draws the diff.
        P::FileEdits { call_id, .. } => call_id.as_deref().is_none_or(str::is_empty),
        P::UserMessage { .. }
        | P::AssistantText { .. }
        | P::ToolCallStarted { .. }
        | P::Error { .. }
        | P::RateLimited { .. }
        | P::PermissionDenied { .. }
        | P::Notice { .. } => true,
        _ => false,
    }
}

/// Whether a closed turn draws the red failure row. The reader's own Stop closes
/// as an error too, and draws nothing.
pub fn draws_failure(completed: &Event) -> bool {
    matches!(&completed.payload, P::TurnCompleted { status: TurnStatus::Error, stop_reason, .. }
        if !stop_reason.as_deref().is_some_and(|r| r.starts_with("aborted")))
}

/// A turn still being walked.
struct Open {
    prompt: Option<Event>,
    work: Vec<Event>,
    cards: Vec<Event>,
    completed: Option<Event>,
    final_text: Option<String>,
    tool_calls: usize,
    messages: usize,
    key: String,
    ends_on_text: bool,
    /// Where each call sits in `work`.
    calls: HashMap<String, usize>,
}

impl Open {
    fn new(prompt: Option<Event>, key: String) -> Self {
        Open {
            prompt,
            work: Vec::new(),
            cards: Vec::new(),
            completed: None,
            final_text: None,
            tool_calls: 0,
            messages: 0,
            key,
            ends_on_text: false,
            calls: HashMap::new(),
        }
    }

    /// What a failed turn's red row says, where the harness gave it words.
    fn failure_sentence(&self) -> Option<&str> {
        let completed = self.completed.as_ref().filter(|c| draws_failure(c))?;
        let P::TurnCompleted { final_text, .. } = &completed.payload else {
            return None;
        };
        final_text.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }

    /// The trailing block a failed turn's red row would say again. A harness
    /// sends that sentence twice, and the red row wins. It must be the turn's
    /// last row and equal the sentence whole, so an agent quoting an error it
    /// recovered from keeps its words.
    fn echoed_failure(&self) -> Option<usize> {
        let sentence = self.failure_sentence()?;
        if !self.ends_on_text {
            return None;
        }
        let (at, said) = self.last_text()?;
        (said.trim() == sentence).then_some(at)
    }

    fn last_text(&self) -> Option<(usize, &str)> {
        self.work.iter().enumerate().rev().find_map(|(i, e)| match &e.payload {
            P::AssistantText { text, .. } => Some((i, text.as_str())),
            _ => None,
        })
    }

    fn close(mut self, spawned: &HashSet<&str>) -> Turn {
        let echoed = self.echoed_failure();
        // An interrupted turn closes with no `final_text`, so its last message
        // stands in. A turn nothing closed never folds and needs none. A failure's
        // own sentence is no message of the agent's: the red row draws it, and
        // here it would fold the last real one away.
        if self.failure_sentence().is_some() {
            self.final_text = None;
        }
        let final_text = match echoed {
            Some(_) => None,
            None => self.final_text.take().or_else(|| {
                self.completed.as_ref()?;
                self.last_text().map(|(_, t)| t.to_string())
            }),
        };
        if let Some(at) = echoed {
            self.work.remove(at);
        }
        let repeated = usize::from(final_text.is_some() && self.ends_on_text);
        let work = group(self.work, spawned);
        let drawn = work.iter().filter(|i| i.draws() && !i.is_prompt()).count();
        Turn {
            prompt: self.prompt,
            cards: self.cards,
            completed: self.completed,
            final_text,
            tool_calls: self.tool_calls,
            messages: self.messages - usize::from(echoed.is_some()).max(repeated),
            rows: drawn - repeated,
            key: self.key,
            work,
        }
    }
}

/// Cuts the main thread into turns. `restarted` collects calls the harness
/// started twice: the first event's id, and the id now standing in for it.
pub(crate) fn turns(events: &[Event], spawned: &HashSet<&str>, restarted: &mut HashMap<String, String>) -> Vec<Turn> {
    let mut turns = Vec::new();
    let mut current: Option<Open> = None;
    for event in events {
        if let P::UserMessage { queued, .. } = &event.payload
            // Typed into a running turn, which answers both: a row, not a turn.
            && !(*queued && current.is_some())
        {
            turns.extend(current.take().map(|t| t.close(spawned)));
            current = Some(Open::new(Some(event.clone()), event.id.clone()));
            continue;
        }
        if matches!(event.payload, P::AgentSwitched { .. }) {
            continue;
        }
        let turn = current.get_or_insert_with(|| Open::new(None, format!("head-{}", event.id)));
        match &event.payload {
            P::TurnCompleted { final_text, .. } => {
                turn.final_text = final_text.clone();
                turn.completed = Some(event.clone());
                turns.extend(current.take().map(|t| t.close(spawned)));
                continue;
            }
            P::MergeCard { .. } | P::IssueCard { .. } | P::SecretRequested { bot: true, .. } => {
                turn.cards.push(event.clone());
                continue;
            }
            P::SecretAnswered { outcome, .. } if draws_secret_answer(outcome) => {
                turn.cards.push(event.clone());
                continue;
            }
            // Drawn on its card.
            P::IssueApproved { .. } => continue,
            P::ToolCallStarted { call_id, .. } => {
                // Codex starts a web search again once it knows the query: one
                // row, under the first's identity so an opened one stays open.
                if let Some(&at) = turn.calls.get(call_id) {
                    let mut again = (**event).clone();
                    restarted.insert(turn.work[at].id.clone(), std::mem::take(&mut again.id));
                    again.id = turn.work[at].id.clone();
                    again.seq = turn.work[at].seq;
                    turn.work[at] = Arc::new(again);
                    continue;
                }
                turn.calls.insert(call_id.clone(), turn.work.len());
                turn.tool_calls += 1;
            }
            P::AssistantText { .. } => turn.messages += 1,
            _ => {}
        }
        if draws_row(event) {
            turn.ends_on_text = matches!(event.payload, P::AssistantText { .. });
        }
        turn.work.push(event.clone());
    }
    turns.extend(current.map(|t| t.close(spawned)));
    turns
}

/// The name a call groups under. A subagent's row is a link and a call that came
/// back with pictures draws them, so neither may go behind a click.
fn group_name<'a>(event: &'a Event, spawned: &HashSet<&str>, pictured: &HashSet<String>) -> Option<&'a str> {
    match &event.payload {
        P::ToolCallStarted {
            call_id,
            name,
            tool_type,
            ..
        } if *tool_type != ToolType::SubagentSpawn
            && !spawned.contains(call_id.as_str())
            && !pictured.contains(call_id) =>
        {
            Some(name)
        }
        _ => None,
    }
}

/// How many things a run touched, and the one where it is one.
fn targets(run: &[Event]) -> (usize, Option<String>) {
    let mut seen = HashSet::new();
    let mut unnamed = 0;
    for event in run {
        if let P::ToolCallStarted {
            name,
            tool_type,
            input,
            title,
            ..
        } = &event.payload
        {
            // One call can ask several questions, and the row counts questions.
            if let Some(asked) = tools::question_count(name, input) {
                unnamed += asked;
                continue;
            }
            match title.clone().or_else(|| tools::summary(name, *tool_type, input)) {
                Some(target) => _ = seen.insert(target),
                None => unnamed += 1,
            }
        }
    }
    let count = seen.len() + unnamed;
    (count, seen.into_iter().next().filter(|_| count == 1))
}

/// Folds runs of calls to one tool. Only a drawn row between two calls splits a
/// run; what draws nothing (a result, an empty thought) is put after the group.
fn group(work: Vec<Event>, spawned: &HashSet<&str>) -> Vec<Item> {
    let pictured: HashSet<String> = work
        .iter()
        .filter_map(|e| match &e.payload {
            P::ToolCallCompleted { call_id, result } if !result.images.is_empty() => Some(call_id.clone()),
            _ => None,
        })
        .collect();

    #[derive(Default)]
    struct Run {
        name: Option<String>,
        calls: Vec<Event>,
        silent: Vec<Event>,
    }
    fn flush(items: &mut Vec<Item>, run: &mut Run) {
        let Run { name, calls, silent } = std::mem::take(run);
        match name {
            Some(name) if calls.len() >= GROUP_MIN => {
                let (targets, target) = targets(&calls);
                let key = format!("group-{}", calls[0].id);
                items.push(Item::Group(ToolGroup {
                    name,
                    calls,
                    targets,
                    target,
                    key,
                }));
            }
            _ => items.extend(calls.into_iter().map(Item::Event)),
        }
        items.extend(silent.into_iter().map(Item::Event));
    }

    let mut items = Vec::new();
    let mut run = Run::default();
    for event in work {
        if run.name.is_some() && !draws_row(&event) {
            run.silent.push(event);
            continue;
        }
        let name = group_name(&event, spawned, &pictured).map(str::to_string);
        if name.is_none() || name != run.name {
            flush(&mut items, &mut run);
        }
        match name {
            Some(name) => {
                run.name = Some(name);
                run.calls.push(event);
            }
            None => items.push(Item::Event(event)),
        }
    }
    flush(&mut items, &mut run);
    items
}
