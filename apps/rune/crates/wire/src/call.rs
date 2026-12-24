//! One call, and the right to drop it.

use std::sync::{Arc, Mutex};

use crate::{Done, Reply};

/// What a dropped call is answered with, so a caller can tell a drop it asked
/// for from a failure.
pub const CANCELLED: &str = "cancelled";

/// Where a call's one answer goes, whoever has it first: the server or a cancel.
#[derive(Clone)]
pub(crate) struct Slot(Arc<Mutex<Option<Done>>>);

impl Slot {
    pub(crate) fn new(done: impl FnOnce(Reply) + Send + 'static) -> Slot {
        Slot(Arc::new(Mutex::new(Some(Box::new(done)))))
    }

    fn take(&self) -> Option<Done> {
        self.0.lock().unwrap().take()
    }

    pub(crate) fn answer(&self, reply: Reply) {
        if let Some(done) = self.take() {
            done(reply);
        }
    }
}

/// A call answered by something other than the wire: where its one answer goes,
/// and what drops it.
pub fn cancellable(done: impl FnOnce(Reply) + Send + 'static) -> (impl FnOnce(Reply) + Send + 'static, Cancel) {
    let slot = Slot::new(done);
    let call = Cancel::new(slot.clone(), None);
    (move |reply| slot.answer(reply), call)
}

/// Drops the call it came with. Letting go of it does nothing.
pub struct Cancel {
    slot: Slot,
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl Cancel {
    pub(crate) fn new(slot: Slot, stop: Option<Box<dyn FnOnce() + Send>>) -> Cancel {
        Cancel { slot, stop }
    }

    /// Answers the call with [`CANCELLED`] now and tells the server to stop, so
    /// the rest of the answer never crosses the wire. Only reads stop there
    /// (`CANCELLABLE` in serve.rs); any other call still runs to its end.
    /// Nothing happens where the answer is already in.
    pub fn cancel(self) {
        if let Some(done) = self.slot.take() {
            if let Some(stop) = self.stop {
                stop();
            }
            done(Err(CANCELLED.into()));
        }
    }
}
