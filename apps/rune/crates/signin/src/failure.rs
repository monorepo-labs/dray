//! A failed call's line, and asking an old server to update (`ServerUpdateLine.tsx`).

use std::collections::HashMap;
use std::rc::Rc;

use rune::{El, Tx, col, icon, row, text};
use ui_base::kit::{Button, Size};
use ui_base::{App, Reply, Value, error_text, icons::dray, type_};

use crate::machines::{LOCAL, machines, name};

/// Why a call failed.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Said(String),
    /// The server predates the call: it answered `unknown command`.
    TooOld {
        server: String,
    },
    /// Nothing here could open the sign-in's page, in the system's own words.
    NoBrowser(String),
}

impl Failure {
    pub fn said(err: &Value) -> Failure {
        Failure::Said(error_text(err))
    }

    /// For a command older servers lack (`invokeNewer`).
    pub fn newer(err: &Value, server: &str) -> Failure {
        let said = error_text(err);
        match said.contains("unknown command") {
            true => Failure::TooOld { server: server.into() },
            false => Failure::Said(said),
        }
    }

    /// It in words, for a sentence of the caller's own.
    pub fn words(&self, app: &App) -> String {
        match self {
            Failure::Said(said) | Failure::NoBrowser(said) => said.clone(),
            Failure::TooOld { server } => format!("{} needs an update", name(app, server)),
        }
    }
}

/// The updates asked for from a line, by the line's key.
#[derive(Default)]
struct Updates(HashMap<String, Update>);

#[derive(Clone, Default)]
struct Update {
    server: String,
    /// The release it ran when Update was pressed; another one back is done.
    from: Option<Option<String>>,
    said: Option<String>,
}

/// The line for `failure`: a server too old for the call asks for an update,
/// anything else reads as itself. `updated` runs once the new release is up.
pub fn failure_line(
    app: &App,
    key: &str,
    failure: Option<&Failure>,
    updated: impl Fn(&mut App, &mut Tx) + 'static,
) -> Option<El> {
    match failure? {
        Failure::Said(said) if said.is_empty() => None,
        Failure::Said(said) | Failure::NoBrowser(said) => Some(
            // On one line, as HTML folds a newline.
            text(said.split_whitespace().collect::<Vec<_>>().join(" "))
                .key(key.to_string())
                .font(type_::UI)
                .color(app.look().c.destructive)
                .wrap_anywhere(),
        ),
        Failure::TooOld { server } => Some(update_line(app, key, server, updated)),
    }
}

/// "<Server> needs an update", with Update on a remote one. This Mac updates
/// with the app, so it gets the line alone.
pub fn update_line(app: &App, key: &str, server: &str, updated: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let look = app.look();
    let update = app
        .part::<Updates>()
        .and_then(|u| u.0.get(key))
        .cloned()
        .unwrap_or_default();
    let now = (machines(app).release)(app, server);
    let updating = update.from.is_some();
    let done = now.connected && !now.restarting && update.from.as_ref().is_some_and(|from| *from != now.version);

    let state = if done { "is up to date" } else { "needs an update" };
    let line = row().min_h(32.0).gap(8.0).items_center().child(
        text(format!("{} {state}", name(app, server)))
            .font(type_::UI)
            .grow(1.0)
            .min_w(0.0)
            .wrap(),
    );
    let line = if server == LOCAL {
        line
    } else if done {
        let updated = Rc::new(updated);
        line.child(
            icon(&dray::CHECK, 16.0)
                .key(format!("{key}/done"))
                .color(look.var("--accent-add"))
                .on_mount(move |app: &mut App, tx| updated(app, tx)),
        )
    } else {
        let (key, server) = (key.to_string(), server.to_string());
        line.child(
            Button::new(format!("{key}/update"))
                .label(if updating { "Updating…" } else { "Update" })
                .size(Size::Sm)
                .spinning(updating)
                .disabled(updating || !now.connected)
                .build(look)
                .on_press(move |app: &mut App, _: &mut Tx| ask(app, &key, &server)),
        )
    };
    let forget = key.to_string();
    col()
        .key(key.to_string())
        .w_full()
        .gap(4.0)
        .on_unmount(move |app: &mut App, _: &mut Tx| drop(app.part_mut::<Updates>().0.remove(&forget)))
        .child(line)
        .children(update.said.map(|said| {
            text(said)
                .font(type_::XS)
                .color(look.c.muted_foreground)
                .wrap_anywhere()
        }))
}

fn ask(app: &mut App, key: &str, server: &str) {
    let machines = machines(app);
    let from = (machines.release)(app, server).version;
    app.part_mut::<Updates>().0.insert(
        key.into(),
        Update {
            server: server.into(),
            from: Some(from),
            said: None,
        },
    );
    let (key, asked) = (key.to_string(), server.to_string());
    let land = move |app: &mut App, reply: Reply, _: &mut Tx| {
        let said = match reply {
            Ok(answer) if answer == "current" => "No newer release yet".to_string(),
            Ok(_) => return,
            Err(e) => error_text(&e),
        };
        // Gone with its line, if the dialog has closed since, or another server's.
        let update = app.part_mut::<Updates>().0.get_mut(&key);
        if let Some(update) = update.filter(|u| u.server == asked) {
            update.from = None;
            update.said = Some(said);
        }
    };
    (machines.update)(app, server, Box::new(land));
}
