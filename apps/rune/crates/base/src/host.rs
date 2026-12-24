use serde_json::Value;
use ui_wire::{Done, Reply};

use crate::App;

/// A question from the server, whose caller waits until it is answered. One
/// dropped unanswered is refused by name, never left in silence.
pub struct HostCall {
    pub cmd: String,
    pub args: Value,
    done: Option<Done>,
}

impl HostCall {
    pub fn new(cmd: &str, args: Value, done: Done) -> HostCall {
        HostCall {
            cmd: cmd.into(),
            args,
            done: Some(done),
        }
    }

    /// Answers it, from any thread.
    pub fn answer(mut self, reply: Reply) {
        self.say(reply);
    }

    fn say(&mut self, reply: Reply) {
        if let Some(done) = self.done.take() {
            done(reply);
        }
    }
}

impl Drop for HostCall {
    fn drop(&mut self) {
        self.say(Err(format!("the app does not answer {}", self.cmd).into()));
    }
}

impl App {
    /// Offers to answer what the server asks of an app, `browser` steps among
    /// it or not. Each question goes round [`crate::Part::host`]. Once a run: the
    /// first offer stands, so one without the browser keeps it from being lent.
    pub fn host(&self, browser: bool) {
        if let Some(handle) = self.handle() {
            self.wire().host(browser, move |cmd, args, done| {
                let call = HostCall::new(cmd, args, done);
                handle.update(move |app, tx| {
                    let parts = app.parts;
                    drop(parts.iter().try_fold(call, |call, p| p.host(call, app, tx)));
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn a_question_nobody_keeps_is_refused_by_name() {
        let (tx, said) = channel();
        drop(HostCall::new(
            "show_session",
            Value::Null,
            Box::new(move |reply| tx.send(reply).unwrap()),
        ));
        assert_eq!(said.recv().unwrap(), Err("the app does not answer show_session".into()));
        assert!(said.recv().is_err());
    }
}
