//! Dray updating itself: finding a release on the reader's channel, fetching
//! it, checking it was ours, and putting it in place of this one.
//!
//! The Tauri app does this with Tauri's updater plugin (`updater.rs`). This is
//! the same feed, the same signing key and the same files, so either app can
//! update into the other: Beta offers this one, and Stable goes back to that.

use std::sync::{LazyLock, PoisonError};

use serde_json::{Value, json};
use ui_base::dray_core::analytics;
use ui_base::{App, Part, Prefs, VERSION, Work};
use ui_updates::updater::{self as shown, Channel};

mod feed;
mod install;
mod release;
mod sign;

use install::{Failed, Kind};
use release::Updater;

pub struct SelfUpdate;

/// What this app is and has fetched. The kind is read as the app starts: once
/// an update renames over it, Linux names a file that is gone.
static UPDATER: LazyLock<Result<Updater, String>> = LazyLock::new(|| {
    let kind = Kind::here()?;
    Ok(Updater::new(feed::base(), kind, ui_base::home().join("updates")))
});

/// Which channel a reader who never said is on. A beta build is on Beta, or a
/// reader who installed one by hand would be handed the stable app at once.
/// Kept as the choice it is, since half a dozen screens read it.
pub fn settle_channel(prefs: &mut Prefs) {
    if prefs.get(shown::CHANNEL).is_none() && VERSION.contains('-') {
        prefs.set(shown::CHANNEL, Channel::Beta.id());
    }
}

impl Part for SelfUpdate {
    fn id(&self) -> &'static str {
        "self-update"
    }

    fn init(&self, app: &mut App) {
        if app.handle().is_some() {
            LazyLock::force(&UPDATER);
        }
    }

    fn answer(&self, cmd: &str, args: &Value, app: &mut App) -> Option<Work> {
        let handle = app.handle()?;
        let channel = Channel::from_id(args["channel"].as_str().unwrap_or_default());
        Some(match cmd {
            "check_update" => Box::new(move || {
                let updater = UPDATER.as_ref().map_err(String::as_str)?;
                let told = |status| {
                    handle.update(move |app, _| shown::report(app, status));
                };
                rt().block_on(updater.check(channel, told))?;
                Ok(Value::Null)
            }),
            "install_update" => Box::new(move || {
                let back = install(channel).map_err(|e| {
                    log::warn!("could not update: {e}");
                    let _in = rt().enter();
                    // The stage alone: the message may name a path of the reader's.
                    analytics::error("update_install", json!({ "stage": e.stage() }));
                    json!({ "stage": e.stage(), "message": e.to_string() })
                })?;
                if back {
                    // Or a reader who comes back to Beta is offered Stable again.
                    handle.update(|app, _| app.prefs.set(shown::CHANNEL, Value::Null));
                }
                handle.quit();
                Ok(Value::Null)
            }),
            _ => return None,
        })
    }
}

/// Puts the fetched release in place and sets the app to start again once this
/// one ends. Whether it was the stable app this went back to.
fn install(channel: Channel) -> Result<bool, Failed> {
    // It would write over the build folder, or over the reader's own Dray.
    if cfg!(debug_assertions) {
        return Err(Failed::Install("a debug build does not update itself".into()));
    }
    let updater = UPDATER.as_ref().map_err(|e| Failed::Install(e.clone()))?;
    // Held to the end, or a newer release landing meanwhile takes this file away.
    let held = updater.pending.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(pending) = held.as_ref().filter(|p| p.channel == channel) else {
        return Err(Failed::Install("no update has been downloaded".into()));
    };
    updater.verify(pending).map_err(Failed::Install)?;
    let back = pending.version < updater.running;
    if back {
        // The stable app reads a channel of its own, which still says Beta.
        if let Err(e) = ui_carry::back_on_stable(&ui_base::home()) {
            log::warn!("the stable app may ask to update to Beta again: {e}");
        }
    }
    // Windows writes over no file that runs. And the stable app takes a server
    // of this one's for a `dray-serve`, and would leave it running.
    let stop = back || cfg!(windows);
    if stop && let Err(e) = part_desktop::server::stop() {
        log::warn!("could not stop the server: {e}");
    }
    let done = updater.kind.install(&pending.file);
    if stop && done.is_err() {
        part_desktop::server::resume();
    }
    done?;
    updater.kind.relaunch()?;
    Ok(back)
}

/// For the core's async functions, on a thread of this crate's own.
fn rt() -> &'static tokio::runtime::Runtime {
    static RT: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
        let mut one = tokio::runtime::Builder::new_multi_thread();
        one.worker_threads(1).enable_all().build().expect("a runtime starts")
    });
    &RT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beta_build_is_on_beta_until_told_otherwise() {
        let mut prefs = Prefs::default();
        settle_channel(&mut prefs);
        let said = VERSION.contains('-').then_some("beta");
        assert_eq!(prefs.str(shown::CHANNEL), said);
        prefs.set(shown::CHANNEL, "stable");
        settle_channel(&mut prefs);
        assert_eq!(prefs.str(shown::CHANNEL), Some("stable"));
    }
}
