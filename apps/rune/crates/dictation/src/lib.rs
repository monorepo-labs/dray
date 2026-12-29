//! Dictation, under the composer's microphone (`parts/dictation`).
//!
//! [`recorder`] is `useRecorder`. [`engine`] is the microphone and the model, in this process: a server has no
//! microphone, so these commands never go to one. [`away`] hands a recording to the server "Transcribe on" names.
#![allow(unexpected_cfgs)]

// `engine` compiles the desktop's files, which name these from their own crate's root.
use dray_core::{attachments, platform, store};
extern crate self as tauri;
#[doc(hidden)]
pub mod async_runtime {
    pub use crate::engine::spawn;
}

mod away;
pub mod engine;
mod level;
mod pretend;
pub mod recorder;
mod sleep;

#[cfg(test)]
mod tests;

use ui_base::{error_text, App, Reply, Value};

/// Makes one of the app's own dictation commands and lands the reply on the UI
/// thread. A snapshot and a test have no engine: their fixtures answer.
fn ask(
    app: &mut App,
    cmd: &'static str,
    args: Value,
    land: impl FnOnce(&mut App, Reply, &mut ui_base::rune::Tx) + Send + 'static,
) {
    #[cfg(test)]
    let land = match tests::hold(app, cmd, &args, Box::new(land)) {
        Some(land) => land,
        None => return,
    };
    let Some(handle) = app.handle() else {
        return app.call(cmd, args, land);
    };
    engine::spawn(async move {
        let reply = match pretend::answer(cmd).filter(|_| pretend::on()) {
            Some(reply) => reply,
            None => engine::answer(cmd, args).await,
        };
        handle.update(move |app, tx| land(app, reply, tx));
    });
}

/// [`ask`] for a call whose reply says nothing.
fn tell(app: &mut App, cmd: &'static str, args: Value) {
    ask(app, cmd, args, move |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("{cmd}: {}", error_text(&e));
        }
    });
}

/// Once, at launch: old recordings go, and the machine's sleep closes the microphone.
pub fn start(app: &App) {
    let Some(handle) = app.handle() else { return };
    let events = handle.clone();
    engine::listen(move |name, payload| {
        events.update(move |app, tx| app.emit(&name, payload, tx));
    });
    sleep::watch(move || handle.update(recorder::interrupted));
    engine::spawn(engine::prune());
}
