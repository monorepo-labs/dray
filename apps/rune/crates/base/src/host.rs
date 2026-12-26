use dray_core::apps::app_selection;
use dray_core::transcription::HOSTED;
use rune::Tx;
use serde_json::Value;
use ui_machines::Net;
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
    /// it or not. Each question goes round [`crate::Part::host`]. Said without
    /// the browser as the app starts, and again once there is one to lend.
    pub(crate) fn host(&self, browser: bool) {
        if let Some(handle) = self.handle() {
            self.wire().host(browser, move |cmd, args, done| {
                // The Island asks for its microphone's level 20 times a second,
                // and nothing of its dictation is drawn here.
                let drawn = !HOSTED.contains(&cmd);
                let call = HostCall::new(cmd, args, done);
                handle.update_if(move |app, tx| {
                    let parts = app.parts;
                    if let Some(call) = parts.iter().try_fold(call, |call, p| p.host(call, app, tx)) {
                        app.asked(call, tx);
                    }
                    drawn
                });
            });
        }
    }

    /// The questions no part owns: what is on screen, and the other machines.
    fn asked(&mut self, call: HostCall, tx: &mut Tx) {
        match call.cmd.as_str() {
            "show_session" => match call.args["sessionId"].as_str() {
                Some(id) => {
                    let id = id.to_string();
                    if let Some(handle) = self.handle() {
                        handle.open();
                    }
                    self.emit("notification_activated", id.into(), tx);
                    call.answer(Ok(Value::Null));
                }
                None => call.answer(Err("show_session wants a sessionId".into())),
            },
            // Only while the window has focus: the island opens on Dray's pick
            // when tapped over Dray.
            "selected_session" => {
                let shown = self.window.get().focused.then(app_selection).flatten();
                call.answer(Ok(shown.into()));
            }
            cmd if Net::answers(cmd) => {
                if let Some(net) = &self.net {
                    let (cmd, args) = (call.cmd.clone(), call.args.clone());
                    net.asked(cmd, args, Box::new(move |reply| call.answer(reply)));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;
    use serde_json::json;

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

    fn ask(app: &mut App, cmd: &str, args: Value) -> Reply {
        let (tx, said) = channel();
        let call = HostCall::new(cmd, args, Box::new(move |reply| tx.send(reply).unwrap()));
        app.asked(call, &mut Tx::default());
        said.recv().unwrap()
    }

    #[test]
    fn a_task_the_island_asks_for_comes_up_as_a_banners_does() {
        struct Notices;
        #[derive(Default)]
        struct Opened(Vec<Value>);
        impl crate::Part for Notices {
            fn id(&self) -> &'static str {
                "notices"
            }
            fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
                assert_eq!(name, "notification_activated");
                app.part_mut::<Opened>().0.push(payload.clone());
            }
        }
        let mut app = App::with_parts(&[&Notices]);
        assert!(ask(&mut app, "show_session", Value::Null).is_err());
        assert_eq!(
            ask(&mut app, "show_session", json!({ "sessionId": "s" })),
            Ok(Value::Null)
        );
        assert_eq!(app.part::<Opened>().unwrap().0, ["s"]);
    }

    #[test]
    fn a_question_about_the_machines_is_refused_where_there_are_no_connections() {
        let mut app = App::bare();
        let refused = "the app does not answer extend_boat";
        assert_eq!(ask(&mut app, "extend_boat", json!({ "id": "a" })), Err(refused.into()));
    }
}
