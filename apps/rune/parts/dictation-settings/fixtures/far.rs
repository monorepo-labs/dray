//! Another machine's server for the tests and the snapshots, which have none.

use std::sync::Arc;

use ui_base::{App, Reply, Value};
use ui_wire::{Address, Done, Remotes};

struct Far<F>(F);

impl<F: Fn(&str, Value) -> Reply + Send + Sync> Remotes for Far<F> {
    fn call(&self, server: &str, _ticket: u64, cmd: &str, args: Value, done: Done) {
        done((self.0)(&format!("{server}/{cmd}"), args));
    }

    fn cancel(&self, _server: &str, _ticket: u64) {}

    fn address(&self, server: &str) -> Result<Address, String> {
        Err(format!("{server} serves no files here"))
    }
}

/// Answers `<server>/<cmd>` for every other machine. New answers for this
/// machine make a new wire, so these go in after them.
pub fn answer_far(app: &App, answer: impl Fn(&str, Value) -> Reply + Send + Sync + 'static) {
    app.wire().reach(Arc::new(Far(answer)));
}
