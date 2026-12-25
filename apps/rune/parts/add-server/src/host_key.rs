//! The question `ssh` asks the first time it meets a server, asked here since
//! the app's `ssh` never stops on a prompt. Yes files the key in known_hosts
//! the way ssh would; from then on ssh itself refuses any other key.

use rune::{col, text};
use ui_base::kit::{Button, Dialog, Layer, Variant};
use ui_base::{App, Reply, error_text, json, radius, type_};
use ui_settings_rows::command_chip;

use crate::wire::HostKey;
use crate::{State, add, state};

/// This machine, as the reader calls it.
const MACHINE: &str = if cfg!(target_os = "macos") { "Mac" } else { "machine" };

/// What a yes goes on to.
#[derive(Clone)]
pub enum Then {
    /// The add that stopped on it, run again as it read when asked.
    Add(add::Attempt),
    /// A saved server, connected.
    Connect(String),
}

pub struct Trust {
    /// Which question this is, so a late answer is not taken for the next one's.
    pub run: u64,
    pub line: String,
    pub key: HostKey,
    pub then: Then,
    pub busy: bool,
    pub error: Option<String>,
}

pub fn ask(app: &mut App, line: String, key: HostKey, then: Then) {
    let state = app.part_mut::<State>();
    state.runs += 1;
    state.trust = Some(Trust {
        run: state.runs,
        line,
        key,
        then,
        busy: false,
        error: None,
    });
}

pub fn trust(app: &mut App) {
    let Some(trust) = app.part_mut::<State>().trust.as_mut().filter(|t| !t.busy) else {
        return;
    };
    trust.busy = true;
    trust.error = None;
    let args = json!({ "line": trust.line, "fingerprint": trust.key.fingerprint });
    let (run, then) = (trust.run, trust.then.clone());
    app.call("trust_host_key", args, move |app, reply, _| {
        answered(app, run, then, reply)
    });
}

/// Cancelled while the key was saving, it goes on all the same, as React's
/// does: the key is filed by then. Another question may be up, and it stays.
pub fn answered(app: &mut App, run: u64, then: Then, reply: Reply) {
    let trust = &mut app.part_mut::<State>().trust;
    let own = trust.as_mut().filter(|t| t.run == run);
    if let Err(e) = reply {
        if let Some(trust) = own {
            trust.busy = false;
            trust.error = Some(error_text(&e));
        }
        return;
    }
    if own.is_some() {
        *trust = None;
    }
    match then {
        Then::Add(attempt) => add::run(app, attempt),
        Then::Connect(id) => app.call("set_server_on", json!({ "id": id, "on": true }), |_, reply, _| {
            if let Err(e) = reply {
                log::warn!("set_server_on: {}", error_text(&e));
            }
        }),
    }
}

pub fn view(app: &App, layer: &mut Layer) {
    let Some(asked) = state(app).and_then(|s| s.trust.as_ref()) else {
        return;
    };
    let look = app.look();
    let c = &look.c;
    let HostKey {
        host,
        key_type,
        fingerprint,
    } = &asked.key;
    let print = col()
        .px(8.0)
        .py(6.0)
        .radius(radius::MD)
        .border(1.0, if look.dark { c.input } else { c.border })
        .border_layout()
        .child(
            text(fingerprint.clone())
                .font(type_::CODE)
                .color(look.var("--popover-foreground"))
                .selectable(true)
                .wrap_anywhere(),
        );
    let check = text("To check it, run this on the server and compare:")
        .font(type_::UI)
        .color(c.muted_foreground)
        .wrap();
    let command = format!("ssh-keygen -lf /etc/ssh/ssh_host_{}_key.pub", key_type.to_lowercase());
    let failed = asked.error.as_ref().map(|e| {
        text(e.clone())
            .font(type_::UI)
            .color(c.destructive)
            .selectable(true)
            .wrap()
    });
    let cancel = Button::new("host-key/cancel")
        .label("Cancel")
        .variant(Variant::Ghost)
        .build(look)
        .on_press(|app: &mut App| app.part_mut::<State>().trust = None);
    let go = Button::new("host-key/trust")
        .label(if asked.busy { "Saving…" } else { "Trust and connect" })
        .disabled(asked.busy)
        .build(look)
        .autofocus()
        .on_press(|app: &mut App| trust(app));
    let mut dialog = Dialog::new("host-key", "Is this the right server?")
        .description(format!(
            "This {MACHINE} has never connected to {host}. Its {key_type} key fingerprint is:"
        ))
        .held()
        .no_cross()
        .child(print)
        .child(check)
        .child(command_chip(app, "host-key/command", &command));
    if let Some(failed) = failed {
        dialog = dialog.child(failed);
    }
    dialog.footer([cancel, go]).build(look, layer, |_: &mut App, _| {});
}
