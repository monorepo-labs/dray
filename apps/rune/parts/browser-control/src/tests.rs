use std::sync::mpsc::channel;

use ui_base::json;
use ui_base::pages::{Done, Pages, Size, Tab};

use super::*;

/// Lent, and never asked for anything but its tabs.
struct Empty;

impl Pages for Empty {
    fn tabs(&self) -> Vec<Tab> {
        Vec::new()
    }
    fn open(&mut self, _: &str, _: &str, _: Option<i32>) -> Result<(), String> {
        Ok(())
    }
    fn close(&mut self, _: i32) {}
    fn activate(&mut self, _: i32) {}
    fn nav(&mut self, _: i32, _: &str) {}
    fn discard(&mut self, _: i32) {}
    fn wake(&mut self, _: i32) {}
    fn zoom(&mut self, _: i32, _: u32) -> Result<(), String> {
        Ok(())
    }
    fn cdp(&mut self, _: i32, _: &str, _: Value, _: Done) {}
    fn lay_out(&mut self, _: i32, _: Option<Size>) {}
    fn keep_live(&mut self, _: i32, _: bool) {}
    fn hold_frame(&mut self, _: i32, _: bool) {}
    fn close_session(&mut self, _: &str) {}
}

/// An app lent one. Not by [`App::lend_browser`], which would empty the tabs the backend's
/// own tests are using.
fn lent() -> App {
    let mut app = App::bare();
    app.part_mut::<Lent>().0 = Some(Box::new(Empty));
    app
}

/// Asks the part `cmd`: whether it kept the call, and what it said to it.
fn asked(app: &mut App, cmd: &str, args: Value) -> (bool, Option<ui_base::Reply>) {
    let (tx, said) = channel();
    let call = HostCall::new(cmd, args, Box::new(move |reply| drop(tx.send(reply))));
    let back = BrowserControl.host(call, app, &mut Tx::default());
    (back.is_none(), said.try_recv().ok())
}

#[test]
fn nothing_is_kept_until_a_browser_is_lent() {
    let step = json!({ "cmd": "browser", "sessionId": "s", "action": { "action": "tabs" } });
    let mut app = App::bare();
    assert_eq!(asked(&mut app, "request", step), (false, None));
    assert_eq!(
        asked(&mut app, "close_session", json!({ "sessionId": "s" })),
        (false, None)
    );
}

#[test]
fn only_the_browsers_own_calls_are_kept() {
    let mut app = lent();
    assert_eq!(
        asked(&mut app, "request", json!({ "cmd": "list_servers" })),
        (false, None)
    );
    assert_eq!(asked(&mut app, "reload_servers", Value::Null), (false, None));
    let closed = asked(&mut app, "close_session", json!({ "sessionId": "s" }));
    assert_eq!(closed, (true, Some(Ok(Value::Null))));
}

#[test]
fn a_verb_this_app_does_not_know_is_named() {
    let mut app = lent();
    let step = json!({ "cmd": "browser", "sessionId": "s", "action": { "action": "levitate" } });
    let (kept, said) = asked(&mut app, "request", step);
    let why = said.unwrap().unwrap_err().to_string();
    assert!(kept && why.contains("levitate"), "{why}");
}
