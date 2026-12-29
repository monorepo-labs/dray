//! Which machine a task runs on: Dray Cloud, Boat and the other providers.
//!
//! No drawing. [`Cloud`] is one store the whole app shares, cloned freely: a
//! view reads it, a handler asks it to do something, and what it waits on runs
//! off the UI thread. It reaches servers and saved picks through a [`Host`].
//!
//! Nothing is asked until something wants it: `want_sandboxes`, `want_account`,
//! `want_bots` and `want_info` are for handlers, never for `draw`.

mod account;
mod api;
mod boat;
mod bots;
mod host;
mod moves;
mod place;
mod release;
mod sandbox;
mod schedule;
mod servers;
mod setup;
#[cfg(test)]
mod testing;
mod warm;

use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use futures::future::BoxFuture;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use tokio::sync::watch;

pub use account::*;
pub use api::*;
pub use boat::*;
pub use bots::*;
pub use host::{Error, Host, Runner};
pub use moves::Unsent;
pub use place::*;
pub use release::*;
pub use sandbox::*;
pub use schedule::*;
pub use servers::*;
pub use setup::*;
pub use warm::*;

/// The store. A clone is the same store.
#[derive(Clone)]
pub struct Cloud(Arc<Inner>);

struct Inner {
    host: RwLock<Arc<dyn Host>>,
    runner: Runner,
    state: Mutex<State>,
    /// Moves whenever the server list does, for whatever waits on a machine.
    servers_moved: watch::Sender<u64>,
}

struct State {
    /// The reader's picks, under React's `localStorage` keys. The host keeps the file.
    saved: Map<String, Value>,
    servers: Vec<Server>,
    placing: place::Placing,
    sandboxes: sandbox::Sandboxes,
    account: account::Account,
    bots: CloudBotsState,
    /// Counts reads of `bots`, so one overtaken by a later read is not drawn over it:
    /// a sign-in or sign-out starts one while another may still be out.
    bot_reads: u64,
    warm: warm::Warm,
    moves: moves::Moves,
}

impl Cloud {
    /// `saved` is everything the host has kept: picks are read out of it by key.
    pub fn new(host: Arc<dyn Host>, runner: Runner, saved: Map<String, Value>) -> Cloud {
        Cloud(Arc::new(Inner {
            host: RwLock::new(host),
            runner,
            state: Mutex::new(State {
                saved,
                placing: Default::default(),
                servers: Vec::new(),
                sandboxes: Default::default(),
                account: Default::default(),
                bots: Default::default(),
                bot_reads: 0,
                warm: Default::default(),
                moves: Default::default(),
            }),
            servers_moved: watch::Sender::new(0),
        }))
    }

    /// Answers from another host from now on, keeping what is held.
    pub fn set_host(&self, host: Arc<dyn Host>) {
        *self.0.host.write().unwrap_or_else(|e| e.into_inner()) = host;
    }

    /// Runs the futures this crate's calls answer with.
    pub fn runner(&self) -> &Runner {
        &self.0.runner
    }

    /// One event from `server`. Only what something has wanted is read again.
    pub fn event(&self, server: &str, name: &str, payload: &Value) {
        match name {
            "live_state" => self.settle_moves(server),
            "plugins_changed" => self.plugins_changed(),
            "account_changed" if server == LOCAL => self.account_changed(),
            "cloud_changed" if server == LOCAL => self.info_changed(payload),
            _ => {}
        }
    }

    fn host(&self) -> Arc<dyn Host> {
        self.0.host.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Never held over an await, nor over anything the runner is given: a still
    /// runner polls it at once.
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changed(&self) {
        self.host().changed();
    }

    /// Keeps `value` under `key`, here and in the host's file.
    fn save(&self, key: &str, value: impl Serialize) {
        self.keep(&mut self.state(), key, value);
    }

    /// Changes one saved value in place, so two threads never lose each other's.
    fn edit<T: DeserializeOwned + Serialize + Default>(&self, key: &str, change: impl FnOnce(&mut T)) {
        let mut state = self.state();
        let value = edited(&state, key, change);
        self.keep(&mut state, key, value);
    }

    /// [`Cloud::edit`], answered once the host's file has it.
    fn edit_now<T: DeserializeOwned + Serialize + Default>(
        &self,
        key: &str,
        change: impl FnOnce(&mut T),
    ) -> BoxFuture<'static, Result<(), String>> {
        let mut state = self.state();
        let value = serde_json::to_value(edited(&state, key, change)).unwrap_or_default();
        state.saved.insert(key.into(), value.clone());
        self.host().save_now(key, value)
    }

    /// The host is told under the lock, so its file takes them in the same order.
    fn keep(&self, state: &mut State, key: &str, value: impl Serialize) {
        let value = serde_json::to_value(value).unwrap_or_default();
        state.saved.insert(key.into(), value.clone());
        self.host().save(key, value);
    }

    /// One saved value. One that no longer reads is one never saved.
    fn saved<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        serde_json::from_value(self.state().saved.get(key)?.clone()).ok()
    }
}

fn edited<T: DeserializeOwned + Default>(state: &State, key: &str, change: impl FnOnce(&mut T)) -> T {
    let held = state.saved.get(key).and_then(|v| T::deserialize(v).ok());
    let mut value = held.unwrap_or_default();
    change(&mut value);
    value
}
