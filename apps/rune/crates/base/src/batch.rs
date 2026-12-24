//! What only an open chat draws is taken in once a second, together, for the chats
//! not on screen (`page_batch.rs`): each on its own would wake the window's thread,
//! hundreds of times a second with a bot at work.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ui_wire::{Event, Signal};

use crate::App;

const WAIT: Duration = Duration::from_secs(1);

/// Takes signals to the window's thread, in the order they came.
type Post = Box<dyn Fn(Vec<Signal>) + Send + Sync>;

pub(crate) struct Batch {
    post: Post,
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    /// The chats on screen. None while the window is out of sight.
    shown: HashSet<String>,
    waiting: Vec<Signal>,
    due: bool,
}

impl Batch {
    pub(crate) fn new(post: impl Fn(Vec<Signal>) + Send + Sync + 'static) -> Arc<Batch> {
        Arc::new(Batch {
            post: Box::new(post),
            held: Mutex::default(),
        })
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Passes `signal` on: at once with all that waited before it, or within the second.
    pub(crate) fn hear(self: &Arc<Batch>, signal: Signal) {
        let mut held = self.held();
        let waits = matches!(&signal, Signal::Event(Event { name, payload, .. })
            if App::of_a_chat(name, payload).is_some_and(|(id, _)| !held.shown.contains(id)));
        held.waiting.push(signal);
        if !waits {
            self.pass_on(&mut held);
        } else if !std::mem::replace(&mut held.due, true) {
            let own = self.clone();
            if let Err(e) = rune::task::spawn_after("batch", WAIT, move || own.flush()) {
                log::warn!("could not set a timer: {e}");
                held.due = false;
                self.pass_on(&mut held);
            }
        }
    }

    /// The chats on screen now. One just opened gets what waited for it.
    pub(crate) fn show(&self, open: Vec<String>) {
        let mut held = self.held();
        if open.iter().any(|id| !held.shown.contains(id)) {
            self.pass_on(&mut held);
        }
        held.shown = open.into_iter().collect();
    }

    fn flush(&self) {
        let mut held = self.held();
        held.due = false;
        self.pass_on(&mut held);
    }

    /// Posted with the lock held, or a later signal could overtake.
    fn pass_on(&self, held: &mut Held) {
        if !held.waiting.is_empty() {
            (self.post)(std::mem::take(&mut held.waiting));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use ui_wire::LOCAL;

    use super::*;

    fn said(id: &str, kind: &str) -> Signal {
        Signal::Event(Event {
            server: LOCAL.into(),
            name: "agent_event".into(),
            payload: json!({ "sessionId": id, "payload": { "type": kind } }),
        })
    }

    /// Whose signals were passed on, post by post.
    type Posts = Arc<Mutex<Vec<Vec<String>>>>;

    fn batch() -> (Arc<Batch>, Posts) {
        let posts = Posts::default();
        let log = posts.clone();
        let batch = Batch::new(move |all| {
            let ids = all.iter().map(|s| match s {
                Signal::Event(e) => e.payload["sessionId"].as_str().unwrap().to_string(),
                _ => "up".into(),
            });
            log.lock().unwrap().push(ids.collect());
        });
        (batch, posts)
    }

    #[test]
    fn only_what_a_chat_off_screen_draws_waits() {
        let (batch, posts) = batch();
        batch.show(vec!["open".into()]);
        batch.hear(said("open", "assistant_text"));
        batch.hear(said("a", "tool_call_started"));
        batch.hear(said("b", "delta"));
        assert_eq!(*posts.lock().unwrap(), [["open"]]);
        batch.flush();
        batch.flush();
        assert_eq!(posts.lock().unwrap()[1..], [["a", "b"]]);
    }

    #[test]
    fn nothing_overtakes_what_waits() {
        let (batch, posts) = batch();
        batch.hear(said("a", "tool_call_started"));
        batch.hear(said("a", "turn_completed"));
        batch.hear(said("b", "reasoning"));
        batch.hear(Signal::Up);
        assert_eq!(*posts.lock().unwrap(), [["a", "a"], ["b", "up"]]);
    }

    #[test]
    fn a_chat_opened_has_what_waited_for_it() {
        let (batch, posts) = batch();
        batch.show(vec!["one".into()]);
        batch.hear(said("two", "assistant_text"));
        batch.show(vec!["one".into()]);
        assert!(posts.lock().unwrap().is_empty());
        batch.show(vec!["two".into()]);
        assert_eq!(*posts.lock().unwrap(), [["two"]]);
        batch.show(Vec::new());
        batch.hear(said("two", "assistant_text"));
        assert_eq!(posts.lock().unwrap().len(), 1, "the window is out of sight");
    }
}
