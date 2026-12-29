//! The task list an agent keeps with its todo tool (`lib/todos.ts`).

use dray_core::events::AgentEventPayload as P;
use serde_json::Value;
use std::collections::HashSet;

use crate::Event;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Pending,
    InProgress,
    Completed,
}

impl Status {
    /// A word it does not know reads as pending: hiding work is the worse mistake.
    fn read(word: Option<&Value>) -> Status {
        match word.and_then(Value::as_str) {
            Some("completed") => Status::Completed,
            Some("in_progress") => Status::InProgress,
            _ => Status::Pending,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Todo {
    pub content: String,
    pub status: Status,
    pub id: Option<String>,
}

/// Whether a call writes the task list. Claude Code, grok, OpenCode and omp each
/// spell the one tool their own way. A merge update is one too, with no list to
/// draw, so ask this apart from [`todo_list`].
pub fn is_todo_call(name: &str) -> bool {
    matches!(name, "TodoWrite" | "todo_write" | "todowrite" | "todo")
}

/// omp's whole list, in phases, off a call's result: its arguments are edits.
/// `None` where the result says nothing of it; empty where the list is now empty.
fn phased(structured: Option<&Value>) -> Option<Vec<Todo>> {
    let phases = structured?.get("details")?.get("phases")?.as_array()?;
    let tasks = phases.iter().filter_map(|p| p.get("tasks")?.as_array()).flatten();
    let read = |task: &Value| {
        let content = task.get("content")?.as_str().filter(|c| !c.is_empty())?;
        let status = task.get("status");
        // Neither work left nor work done.
        if status.and_then(Value::as_str) == Some("abandoned") {
            return None;
        }
        Some(Todo {
            content: content.into(),
            status: Status::read(status),
            id: None,
        })
    };
    Some(tasks.filter_map(read).collect())
}

struct Item {
    id: Option<String>,
    content: Option<String>,
    status: Status,
}

impl Item {
    fn todo(&self) -> Option<Todo> {
        Some(Todo {
            content: self.content.clone()?,
            status: self.status,
            id: self.id.clone(),
        })
    }
}

/// What one call wrote, before deciding what it means for the list.
struct Written {
    merge: bool,
    items: Vec<Item>,
}

fn written(input: &Value) -> Option<Written> {
    let word = |item: &Value, key: &str| Some(item.get(key)?.as_str()?.to_string());
    let items: Vec<_> = input
        .get("todos")?
        .as_array()?
        .iter()
        .filter(|item| item.is_object() || item.is_array())
        .map(|item| Item {
            id: word(item, "id"),
            content: word(item, "content").filter(|c| !c.is_empty()),
            status: Status::read(item.get("status")),
        })
        .collect();
    let merge = input.get("merge") == Some(&Value::Bool(true));
    (!items.is_empty()).then_some(Written { merge, items })
}

/// The list one call draws on its own row, or `None` where it has none to draw.
/// `structured` is the call's result, where omp's list is.
pub fn todo_list(name: &str, input: &Value, structured: Option<&Value>) -> Option<Vec<Todo>> {
    if !is_todo_call(name) {
        return None;
    }
    let list = match name {
        "todo" => phased(structured)?,
        _ => written(input)?.items.iter().filter_map(Item::todo).collect(),
    };
    (!list.is_empty()).then_some(list)
}

/// Lays one write onto the list before it. A merge names ids and statuses and
/// often no words, so read as a list of its own it would lose the whole one.
fn fold(previous: Option<Vec<Todo>>, call: &Written) -> Option<Vec<Todo>> {
    let Some(mut list) = previous.clone().filter(|_| call.merge) else {
        let list: Vec<_> = call.items.iter().filter_map(Item::todo).collect();
        // One with nothing to draw leaves the last standing.
        return if list.is_empty() { previous } else { Some(list) };
    };
    let known: HashSet<_> = list.iter().map(|t| t.id.clone()).collect();
    for todo in &mut list {
        let update = call.items.iter().find(|i| i.id.is_some() && i.id == todo.id);
        if let Some(update) = update {
            todo.status = update.status;
            if let Some(content) = &update.content {
                todo.content = content.clone();
            }
        }
    }
    let added = call.items.iter().filter(|i| !known.contains(&i.id));
    list.extend(added.filter_map(Item::todo));
    Some(list)
}

/// Whether `next` is different work rather than the same list moved on: no line
/// in common. A tick keeps every line, so this alone is news worth opening for.
pub fn starts_new_list(previous: Option<&[Todo]>, next: &[Todo]) -> bool {
    let previous = previous.unwrap_or_default();
    !next.iter().any(|t| previous.iter().any(|p| p.content == t.content)) || previous.is_empty()
}

/// The session's list now, read forwards since a merge only means anything
/// against the list it updates. A finished one is kept: it is what got done.
pub fn current_todos(events: &[Event]) -> Option<Vec<Todo>> {
    let mut list = None;
    let mut phased_calls = HashSet::new();
    // A subagent keeps a list of its own, which is not the conversation's.
    for event in events.iter().filter(|e| e.subagent.is_none()) {
        match &event.payload {
            P::ToolCallCompleted { call_id, result } if phased_calls.contains(call_id) => {
                if let Some(read) = phased(result.structured.as_ref()) {
                    list = Some(read).filter(|l| !l.is_empty());
                }
            }
            P::ToolCallStarted { call_id, name, .. } if name == "todo" => {
                phased_calls.insert(call_id);
            }
            P::ToolCallStarted { name, input, .. } if is_todo_call(name) => {
                if let Some(call) = written(input) {
                    list = fold(list, &call);
                }
            }
            _ => {}
        }
    }
    list
}
