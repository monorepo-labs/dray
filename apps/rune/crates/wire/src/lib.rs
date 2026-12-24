//! The app's half of the serve wire (SERVE-PLAN.md): calls out, events in.
//!
//! The app is a client and owns no server. It attaches to the one whose
//! `serve-port` and `serve-token` sit in `DRAY_HOME`, and keeps trying while
//! there is none. A snapshot runs on [`Wire::fixture`] instead, which answers
//! from JSON and opens no socket.

mod live;

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

/// What the connection tells the UI.
#[derive(Debug)]
pub enum Signal {
    Up,
    /// The reason, for a reader.
    Down(String),
    Event {
        name: String,
        payload: Value,
    },
}

/// `ok`, or `err` as the server gave it: a string, or `{message, code, …}`.
pub type Reply = Result<Value, Value>;

/// Answers one call in a snapshot.
pub type Answer = Arc<dyn Fn(&Value) -> Reply + Send + Sync>;

#[derive(Clone)]
pub enum Wire {
    Live(live::Live),
    Fixture(Arc<HashMap<String, Answer>>),
}

impl Wire {
    /// Starts the connection loop on a thread of its own. `on_signal` runs on
    /// that thread, in the order things happened, before any reply sent after.
    pub fn attach(on_signal: impl Fn(Signal) + Send + Sync + 'static) -> Wire {
        Wire::Live(live::Live::start(Arc::new(on_signal)))
    }

    /// A wire with no server behind it. A command it has no answer for fails,
    /// naming itself, so a scene that forgot one says which.
    pub fn fixture(answers: HashMap<String, Answer>) -> Wire {
        Wire::Fixture(Arc::new(answers))
    }

    /// Sends `cmd` with camelCase `args`, as `invoke` does in the React app,
    /// and hands `done` the reply on some other thread.
    pub fn call(&self, cmd: &str, args: Value, done: impl FnOnce(Reply) + Send + 'static) {
        match self {
            Wire::Live(live) => live.call(cmd, args, done),
            Wire::Fixture(answers) => done(match answers.get(cmd) {
                Some(answer) => answer(&args),
                None => Err(Value::String(format!("no fixture for `{cmd}`"))),
            }),
        }
    }
}

/// The sentence in an error reply, whichever of its two shapes it came in.
pub fn error_text(err: &Value) -> String {
    err.as_str()
        .or_else(|| err["message"].as_str())
        .map_or_else(|| err.to_string(), str::to_string)
}
