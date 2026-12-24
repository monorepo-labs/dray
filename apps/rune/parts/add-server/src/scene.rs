//! What a snapshot or a test can't reach by answering calls: words typed, a
//! button pressed, and a call still out.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rune::{TextEdit, Tx};
use ui_base::{App, Reply, Value};

use crate::setup::Step;
use crate::wire::Stage;
use crate::{State, add, host_key, setup, tailnet};

/// Every call made, in order, with what it carried.
pub type Sent = Arc<Mutex<Vec<(String, Value)>>>;

/// What the server says to each command, or refuses it with.
pub fn replies(app: &mut App, replies: &[(&str, Reply)]) -> Sent {
    let cmds: Vec<_> = replies.iter().map(|(cmd, _)| *cmd).collect();
    let said: HashMap<_, _> = replies.iter().map(|(cmd, r)| (cmd.to_string(), r.clone())).collect();
    let sent = Sent::default();
    let calls = sent.clone();
    app.answer_with(&cmds, move |cmd, args| {
        calls.lock().unwrap().push((cmd.to_string(), args.clone()));
        said[cmd].clone()
    });
    sent
}

/// Types into Add server's SSH form.
pub fn type_ssh(app: &mut App, line: &str, name: &str) {
    if let Some(add) = &mut app.part_mut::<State>().add {
        add.line = TextEdit::new(line);
        add.name = TextEdit::new(name);
    }
}

/// Moves Add server to its other form and types into that.
pub fn type_address(app: &mut App, url: &str, token: &str, name: &str) {
    if let Some(add) = &mut app.part_mut::<State>().add {
        add.via_ssh = false;
        add.url = TextEdit::new(url);
        add.token = TextEdit::new(token);
        add.name = TextEdit::new(name);
    }
}

/// Presses Add.
pub fn submit(app: &mut App) {
    add::submit(app);
}

/// Add pressed and still waiting, at `stage` once it has said one.
pub fn adding(app: &mut App, stage: Option<&str>) {
    if let Some(add) = &mut app.part_mut::<State>().add {
        add.started = true;
        add.ticket = Some("scene".into());
        add.stage = match stage {
            Some("connecting") => Some(Stage::Connecting),
            Some("finding") => Some(Stage::Finding),
            Some("starting") => Some(Stage::Starting),
            _ => None,
        };
    }
}

/// Presses the host key's yes.
pub fn trust(app: &mut App) {
    host_key::trust(app);
}

/// The host key's yes, pressed and still saving, or refused.
pub fn trusting(app: &mut App, error: Option<&str>) {
    if let Some(trust) = &mut app.part_mut::<State>().trust {
        trust.busy = error.is_none();
        trust.error = error.map(str::to_string);
    }
}

/// The setup still asking what is there.
pub fn looking(app: &mut App) {
    if let Some(setup) = &mut app.part_mut::<State>().setup {
        setup.step = Step::Looking;
        setup.error = None;
    }
}

/// Flips a tool's switch.
pub fn toggle(app: &mut App, tool: &str) {
    setup::toggle(app, tool);
}

/// Presses Install.
pub fn install(app: &mut App) {
    setup::install(app);
}

/// An install still running, with `lines` printed.
pub fn installing(app: &mut App, lines: &[&str]) {
    if let Some(setup) = &mut app.part_mut::<State>().setup {
        setup.step = Step::Installing;
        setup.error = None;
        setup.unfinished.clear();
        setup.printing = true;
        setup.log = lines.iter().map(|l| setup::break_all(l)).collect();
    }
}

/// The server started and not up yet.
pub fn connecting(app: &mut App) {
    if let Some(setup) = &mut app.part_mut::<State>().setup {
        setup.step = Step::Connecting(None);
        setup.error = None;
    }
}

/// A need's button, pressed and still out, or failed.
pub fn pressed(app: &mut App, server: &str, need: &Value, error: Option<&str>) {
    if let Some(press) = tailnet::Press::new(need, error.is_none(), error) {
        app.part_mut::<State>().presses.insert(server.into(), press);
    }
}

/// Opens the Tailscale guide.
pub fn guide(app: &mut App) {
    app.part_mut::<State>().guide = Some("scene".into());
}

/// One event from the server, as the app hands it to this part.
pub fn hears(app: &mut App, name: &str, payload: Value) {
    use ui_base::Part;
    crate::AddServer.event(name, &payload, app, &mut Tx::default());
}

/// Cancels the host key's question.
pub fn leave_key(app: &mut App) {
    app.part_mut::<State>().trust = None;
}

/// What an install that has ended had printed.
pub fn printed(app: &mut App, lines: &[&str]) {
    if let Some(setup) = &mut app.part_mut::<State>().setup {
        setup.log = lines.iter().map(|l| setup::break_all(l)).collect();
    }
}
