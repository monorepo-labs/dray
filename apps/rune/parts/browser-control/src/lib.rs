//! What agents drive: the `dray browser` verbs, screenshots and recording.
//!
//! It draws nothing. The server asks through [`Part::host`], the verbs are the
//! Tauri app's own `automation.rs` compiled in by path, and the pages are
//! whatever was lent with [`App::lend_browser`]. In a build with none to lend the server is offered no
//! browser and runs its headless Chromium.
//!
//! What the browser pane draws of it arrives as React's own events, through
//! `Part::event`: `browser_driven{sessionId,run,tab,verb}`,
//! `browser_shooting{sessionId,shooting,shot,tab}` and
//! `browser_recording{sessionId,recording,tab}`.

mod backend;

use std::collections::HashSet;

// Named as `automation.rs` names them, from the crate it was written in.
use dray_core::store::{SessionIndexItem, SessionStatus};
use dray_core::{idle, recording, spawn, store};
use dray_proto::Request;
use rune::Tx;
use ui_base::pages::Lent;
use ui_base::{App, HostCall, Part, Value};

pub struct BrowserControl;

/// Puts the verbs on the browser just lent.
fn connect(app: &mut App) {
    let Some(handle) = app.handle() else { return };
    let (emitter, sweeper) = (handle.clone(), handle.clone());
    let Some(gauge) = app.part::<Lent>().and_then(|lent| Some(lent.0.as_deref()?.gauge())) else {
        return;
    };
    backend::connect(backend::Ui {
        post: Box::new(move |job| {
            handle.update_if(move |app, _| match app.part_mut::<Lent>().0.as_deref_mut() {
                Some(pages) => job(pages),
                None => false,
            });
        }),
        emit: Box::new(move |event, payload| {
            emitter.update(move |app, tx| app.emit(event, payload, tx));
        }),
        gauge,
        sweep: Box::new(move |memory| {
            sweeper.update_if(move |app, _| {
                backend::turns(working(app));
                let pages = app.part_mut::<Lent>().0.as_deref_mut();
                pages.is_some_and(|pages| backend::sweep(pages, memory))
            });
        }),
    });
}

/// The sessions whose browser is in use by a turn that runs. A bot's chat may be
/// several and its routines run beside it, all on one browser, so any of them is all.
fn working(app: &App) -> HashSet<String> {
    let store = &app.store;
    let runs = |i: &&SessionIndexItem| store.status(i) == SessionStatus::InProgress;
    let bot = |i: &SessionIndexItem| store.bot_at(&i.cwd).map(|b| b.id.as_str());
    let bots: HashSet<&str> = store.sessions.iter().filter(runs).filter_map(bot).collect();
    let shares = |i: &&SessionIndexItem| runs(i) || bot(i).is_some_and(|b| bots.contains(b));
    let listed = store.sessions.iter().filter(shares).map(|i| i.session_id.clone());
    // An agent may browse for a session no list names.
    listed.chain(backend::sessions().filter(|id| store.busy(id))).collect()
}

/// Reads the tabs again.
fn refresh(app: &mut App) {
    if let Some(pages) = app.part_mut::<Lent>().0.as_deref() {
        backend::refresh(pages);
    }
}

impl Part for BrowserControl {
    fn id(&self) -> &'static str {
        "browser-control"
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _tx: &mut Tx) {
        let tab = || payload["tab"].as_i64().and_then(|id| i32::try_from(id).ok());
        match name {
            "browser_lent" => {
                connect(app);
                refresh(app);
            }
            "browser_changed" => refresh(app),
            // Heard as it happens, or a page would sleep by when its turn was last seen to run.
            "session_status" => backend::turns(working(app)),
            "browser_navigated" => {
                if let Some(tab) = tab() {
                    backend::navigated(tab);
                }
            }
            "browser_logged" => {
                if let (Some(tab), Some(text)) = (tab(), payload["text"].as_str()) {
                    backend::logged(tab, payload["error"] == true, text.into());
                }
            }
            _ => {}
        }
    }

    fn host(&self, call: HostCall, app: &mut App, _tx: &mut Tx) -> Option<HostCall> {
        if app.part::<Lent>().is_none_or(|lent| lent.0.is_none()) {
            return Some(call);
        }
        match call.cmd.as_str() {
            // Its other requests are about the machine list.
            "request" if call.args["cmd"] == "browser" => match serde_json::from_value(call.args.clone()) {
                Ok(Request::Browser(step)) => backend::spawn(async move {
                    let response = backend::run(step).await;
                    call.answer(serde_json::to_value(response).map_err(|e| e.to_string().into()));
                }),
                Ok(_) => return Some(call),
                // A verb newer than this app, by name.
                Err(e) => call.answer(Err(e.to_string().into())),
            },
            "close_session" => {
                if let Some(session) = call.args["sessionId"].as_str() {
                    backend::close_session(session);
                }
                call.answer(Ok(Value::Null));
            }
            _ => return Some(call),
        }
        None
    }
}

#[cfg(test)]
mod tests;
